import Combine
import Foundation

public enum ProviderToggleField: String, Sendable {
    case enabled
    case notch
}

public enum SkiveTab: String, CaseIterable, Sendable {
    case overview
    case settings
}

public enum CoreBridgeError: LocalizedError, Sendable {
    case cliNotFound(searchedPaths: [String])
    case nonZeroExit(code: Int32, stderr: String)
    case timedOut(seconds: Int)
    case decodeFailed(String)
    case launchFailed(String)

    public var errorDescription: String? {
        switch self {
        case .cliNotFound(let paths):
            return "skive-cli not found (checked: \(paths.joined(separator: ", "))). Build skive-cli or set SKIVE_CLI_PATH."
        case .nonZeroExit(let code, let stderr):
            let trimmed = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? "skive-cli exited with status \(code)" : trimmed
        case .timedOut(let seconds):
            return "skive-cli timed out after \(seconds)s"
        case .decodeFailed(let detail):
            return "Failed to parse skive-cli output: \(detail)"
        case .launchFailed(let detail):
            return "Failed to launch skive-cli: \(detail)"
        }
    }
}

public struct NotchMenuSummary: Equatable, Sendable, Identifiable {
    public let provider: ProviderID
    public let shortCode: String
    public let percentText: String
    public let health: QuotaHealth

    public var id: ProviderID { provider }
}

private final class DataBufferBox: @unchecked Sendable {
    private let lock = NSLock()
    private var storage = Data()

    func set(_ data: Data) {
        lock.lock()
        storage = data
        lock.unlock()
    }

    func get() -> Data {
        lock.lock()
        defer { lock.unlock() }
        return storage
    }
}

private final class FlagBox: @unchecked Sendable {
    private let lock = NSLock()
    private var flag = false

    func set() {
        lock.lock()
        flag = true
        lock.unlock()
    }

    func get() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return flag
    }
}

public struct CoreBridge: Sendable {
    public let explicitCLIPath: String?

    public init(explicitCLIPath: String? = nil) {
        self.explicitCLIPath = explicitCLIPath
    }

    public static func mergedSubprocessPath(
        existing: String? = ProcessInfo.processInfo.environment["PATH"],
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String {
        let localBin = homeDirectory
            .appendingPathComponent(".local", isDirectory: true)
            .appendingPathComponent("bin", isDirectory: true)
            .path
        let required = ["/opt/homebrew/bin", "/usr/local/bin", localBin]
        var parts: [String] = []
        var seen = Set<String>()
        for entry in required {
            if seen.insert(entry).inserted {
                parts.append(entry)
            }
        }
        if let existing, !existing.isEmpty {
            for entry in existing.split(separator: ":").map(String.init) where !entry.isEmpty {
                if seen.insert(entry).inserted {
                    parts.append(entry)
                }
            }
        }
        return parts.joined(separator: ":")
    }

    public static func candidateCLIPaths(
        explicitCLIPath: String? = nil,
        bundleURL: URL = Bundle.main.bundleURL,
        executableURL: URL? = Bundle.main.executableURL,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> [URL] {
        var candidates: [URL] = []

        if let explicitCLIPath, !explicitCLIPath.isEmpty {
            candidates.append(URL(fileURLWithPath: explicitCLIPath))
        }
        if let envPath = environment["SKIVE_CLI_PATH"], !envPath.isEmpty {
            candidates.append(URL(fileURLWithPath: envPath))
        }
        if let legacyEnvPath = environment["BRIM_CLI_PATH"], !legacyEnvPath.isEmpty {
            candidates.append(URL(fileURLWithPath: legacyEnvPath))
        }

        // 1. Inside Skive.app/Contents/MacOS/skive-cli
        candidates.append(
            bundleURL
                .appendingPathComponent("Contents", isDirectory: true)
                .appendingPathComponent("MacOS", isDirectory: true)
                .appendingPathComponent("skive-cli", isDirectory: false)
        )

        // 2. Sibling of executable (e.g. .build/release/skive-cli or Contents/MacOS/skive-cli)
        if let execDir = executableURL?.deletingLastPathComponent() {
            candidates.append(execDir.appendingPathComponent("skive-cli", isDirectory: false))
        }

        // 3. PATH entries (always including /opt/homebrew/bin, /usr/local/bin, $HOME/.local/bin)
        let mergedPath = mergedSubprocessPath(existing: environment["PATH"], homeDirectory: homeDirectory)
        for dir in mergedPath.split(separator: ":").map(String.init) where !dir.isEmpty {
            candidates.append(URL(fileURLWithPath: dir, isDirectory: true).appendingPathComponent("skive-cli", isDirectory: false))
        }

        // 4. Dev cargo target outputs relative to CWD or parent
        let cwd = URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
        for base in [cwd, cwd.deletingLastPathComponent()] {
            candidates.append(base.appendingPathComponent("target/release/skive-cli"))
            candidates.append(base.appendingPathComponent("target/debug/skive-cli"))
        }

        // Deduplicate preserving priority order
        var seen = Set<String>()
        return candidates.filter { seen.insert($0.standardizedFileURL.path).inserted }
    }

    public static func defaultStatusCacheURL(
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> URL {
        for key in ["SKIVE_DATA_DIR", "BRIM_DATA_DIR"] {
            if let overrideDir = environment[key], !overrideDir.isEmpty {
                return URL(fileURLWithPath: overrideDir, isDirectory: true)
                    .appendingPathComponent("status.json", isDirectory: false)
            }
        }
        if let xdgCache = environment["XDG_CACHE_HOME"], !xdgCache.isEmpty {
            return URL(fileURLWithPath: xdgCache, isDirectory: true)
                .appendingPathComponent("skive", isDirectory: true)
                .appendingPathComponent("status.json", isDirectory: false)
        }
        return homeDirectory
            .appendingPathComponent(".cache", isDirectory: true)
            .appendingPathComponent("skive", isDirectory: true)
            .appendingPathComponent("status.json", isDirectory: false)
    }

    public func readLocalStatusCache() -> StatusCachePayload? {
        let url = Self.defaultStatusCacheURL()
        guard let data = try? Data(contentsOf: url) else {
            return nil
        }
        return try? SkiveJSONCoding.makeDecoder().decode(StatusCachePayload.self, from: data)
    }

    public func resolveCLIURL() throws -> URL {
        let fm = FileManager.default
        let candidates = Self.candidateCLIPaths(explicitCLIPath: explicitCLIPath)
        for url in candidates {
            let path = url.standardizedFileURL.path
            if fm.isExecutableFile(atPath: path) {
                return url
            }
        }
        throw CoreBridgeError.cliNotFound(searchedPaths: candidates.map { $0.path })
    }

    public func fetchSnapshot() async throws -> SnapshotResponse {
        let data = try await runCLI(arguments: ["snapshot", "--json"], timeoutSeconds: 25)
        do {
            return try SkiveJSONCoding.makeDecoder().decode(SnapshotResponse.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func fetchAdvisor(weight: TaskWeight = .medium) async throws -> AdvisorResponse {
        let data = try await runCLI(
            arguments: ["advisor", "--weight", weight.rawValue, "--json"],
            timeoutSeconds: 15
        )
        do {
            return try SkiveJSONCoding.makeDecoder().decode(AdvisorResponse.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func fetchAuthAccounts() async throws -> [StoredAccountSummary] {
        let data = try await runCLI(arguments: ["auth", "list", "--json"], timeoutSeconds: 10)
        do {
            return try SkiveJSONCoding.makeDecoder().decode([StoredAccountSummary].self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func loginAntigravity() async throws -> String {
        let data = try await runCLI(arguments: ["auth", "login", "antigravity"], timeoutSeconds: 180)
        return String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "Signed in."
    }

    public func removeAuthAccount(id: String) async throws {
        _ = try await runCLI(arguments: ["auth", "remove", id], timeoutSeconds: 10)
    }

    public func fetchProviders() async throws -> [ProviderDescriptor] {
        let data = try await runCLI(arguments: ["providers", "--json"], timeoutSeconds: 15)
        do {
            return try SkiveJSONCoding.makeDecoder().decode([ProviderDescriptor].self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func fetchConfig() async throws -> AppConfig {
        let data = try await runCLI(arguments: ["config", "get", "--json"], timeoutSeconds: 10)
        do {
            return try SkiveJSONCoding.makeDecoder().decode(AppConfig.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func setConfig(key: String, value: String) async throws -> AppConfig {
        let data = try await runCLI(arguments: ["config", "set", key, value], timeoutSeconds: 10)
        do {
            return try SkiveJSONCoding.makeDecoder().decode(AppConfig.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func toggleProvider(
        slug: String,
        field: ProviderToggleField,
        value: Bool? = nil
    ) async throws -> AppConfig {
        var args = ["config", "toggle-provider", slug, field.rawValue]
        if let value {
            args.append(value ? "true" : "false")
        }
        let data = try await runCLI(arguments: args, timeoutSeconds: 10)
        do {
            return try SkiveJSONCoding.makeDecoder().decode(AppConfig.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    public func runDoctor() async throws -> DoctorReport {
        let data = try await runCLI(arguments: ["doctor", "--json"], timeoutSeconds: 15)
        do {
            return try SkiveJSONCoding.makeDecoder().decode(DoctorReport.self, from: data)
        } catch {
            throw CoreBridgeError.decodeFailed(error.localizedDescription)
        }
    }

    private func runCLI(arguments: [String], timeoutSeconds: Int) async throws -> Data {
        let cliURL = try resolveCLIURL()

        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                process.executableURL = cliURL
                process.arguments = arguments

                var env = ProcessInfo.processInfo.environment
                env["PATH"] = Self.mergedSubprocessPath(existing: env["PATH"])
                process.environment = env

                let stdoutPipe = Pipe()
                let stderrPipe = Pipe()
                process.standardOutput = stdoutPipe
                process.standardError = stderrPipe

                do {
                    try process.run()
                } catch {
                    continuation.resume(
                        throwing: CoreBridgeError.launchFailed(error.localizedDescription)
                    )
                    return
                }

                let timedOut = FlagBox()
                let timeoutItem = DispatchWorkItem {
                    if process.isRunning {
                        timedOut.set()
                        process.terminate()
                    }
                }
                DispatchQueue.global(qos: .utility).asyncAfter(
                    deadline: .now() + .seconds(timeoutSeconds),
                    execute: timeoutItem
                )

                let stdoutBox = DataBufferBox()
                let stderrBox = DataBufferBox()
                let ioGroup = DispatchGroup()

                ioGroup.enter()
                DispatchQueue.global(qos: .userInitiated).async {
                    stdoutBox.set(stdoutPipe.fileHandleForReading.readDataToEndOfFile())
                    ioGroup.leave()
                }

                ioGroup.enter()
                DispatchQueue.global(qos: .userInitiated).async {
                    stderrBox.set(stderrPipe.fileHandleForReading.readDataToEndOfFile())
                    ioGroup.leave()
                }

                ioGroup.wait()
                process.waitUntilExit()
                timeoutItem.cancel()

                if timedOut.get() {
                    continuation.resume(throwing: CoreBridgeError.timedOut(seconds: timeoutSeconds))
                    return
                }

                if process.terminationStatus != 0 {
                    let stderrStr = String(data: stderrBox.get(), encoding: .utf8) ?? ""
                    continuation.resume(
                        throwing: CoreBridgeError.nonZeroExit(
                            code: process.terminationStatus,
                            stderr: stderrStr
                        )
                    )
                    return
                }

                continuation.resume(returning: stdoutBox.get())
            }
        }
    }
}

@MainActor
public final class SkiveStore: ObservableObject {
    @Published public private(set) var config: AppConfig = .default
    @Published public private(set) var snapshots: [ProviderSnapshot] = []
    @Published public private(set) var bestPool: BestPoolRecommendation?
    @Published public private(set) var sparklineHistory: [ProviderID: [Double]] = [:]
    @Published public private(set) var depletionEtas: [ProviderID: Int] = [:]
    @Published public private(set) var authAccounts: [StoredAccountSummary] = []
    @Published public private(set) var isAuthenticating: Bool = false
    @Published public private(set) var authStatusMessage: String?
    @Published public private(set) var providers: [ProviderDescriptor] = SkiveStore.fallbackDescriptors(from: .default)
    @Published public private(set) var lastGeneratedAt: Date?
    @Published public private(set) var doctorReport: DoctorReport?
    @Published public private(set) var isRefreshing: Bool = false
    @Published public private(set) var isMutatingConfig: Bool = false
    @Published public private(set) var lastError: String?
    @Published public private(set) var cliAvailable: Bool = true
    @Published public private(set) var resolvedCLIPath: String?
    @Published public var activeTab: SkiveTab = .overview
    @Published public private(set) var selectedAccountIndices: [ProviderID: Int] = [:]

    public var onConfigUpdated: ((AppConfig) -> Void)?
    public var onSnapshotsUpdated: (() -> Void)?

    private let bridge: CoreBridge
    private var previousRemainingPct: [ProviderID: Double] = [:]

    public init(bridge: CoreBridge = CoreBridge()) {
        self.bridge = bridge
        self.resolvedCLIPath = try? bridge.resolveCLIURL().path
        self.cliAvailable = resolvedCLIPath != nil
        if let cached = bridge.readLocalStatusCache() {
            self.bestPool = cached.bestPool
            self.lastGeneratedAt = cached.updatedAt
            for item in cached.providers {
                if let pid = ProviderID(anyIdentifier: item.slug), let eta = item.depletionEtaMins {
                    self.depletionEtas[pid] = eta
                }
            }
        }
    }

    public func bootstrap() async {
        await refreshConfigAndProviders()
        await refreshAuthAccounts()
        await refreshSnapshots()
    }

    public func refreshConfigAndProviders() async {
        do {
            let loadedConfig = try await bridge.fetchConfig()
            config = loadedConfig
            providers = try await bridge.fetchProviders()
            cliAvailable = true
            resolvedCLIPath = try? bridge.resolveCLIURL().path
            lastError = nil
            onConfigUpdated?(loadedConfig)
        } catch {
            cliAvailable = (try? bridge.resolveCLIURL()) != nil
            lastError = error.localizedDescription
        }
    }

    public func refreshAuthAccounts() async {
        if let list = try? await bridge.fetchAuthAccounts() {
            authAccounts = list
        }
    }

    public func signInWithGoogleAntigravity() async {
        guard !isAuthenticating else { return }
        isAuthenticating = true
        authStatusMessage = "Waiting for browser sign-in..."
        defer { isAuthenticating = false }

        do {
            let message = try await bridge.loginAntigravity()
            authStatusMessage = message
            lastError = nil
            await refreshAuthAccounts()
            await refreshSnapshots()
        } catch {
            authStatusMessage = nil
            lastError = error.localizedDescription
        }
    }

    public func removeAccount(id: String) async {
        do {
            try await bridge.removeAuthAccount(id: id)
            authStatusMessage = "Removed account."
            lastError = nil
            await refreshAuthAccounts()
            await refreshSnapshots()
        } catch {
            lastError = error.localizedDescription
        }
    }

    public func refreshSnapshots() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }

        do {
            let response = try await bridge.fetchSnapshot()
            config = response.config
            snapshots = response.snapshots
            bestPool = response.bestPool
            lastGeneratedAt = response.generatedAt
            cliAvailable = true
            resolvedCLIPath = try? bridge.resolveCLIURL().path
            lastError = nil
            recordSparklinesAndCheckAlerts(response.snapshots)
            syncProviderFlagsFromConfig()

            if let cached = bridge.readLocalStatusCache() {
                if bestPool == nil {
                    bestPool = cached.bestPool
                }
                var etas: [ProviderID: Int] = [:]
                for item in cached.providers {
                    if let pid = ProviderID(anyIdentifier: item.slug), let eta = item.depletionEtaMins {
                        etas[pid] = eta
                    }
                }
                depletionEtas = etas
            }

            if let list = try? await bridge.fetchProviders() {
                providers = list
            }
            onConfigUpdated?(response.config)
            onSnapshotsUpdated?()
        } catch {
            // Preserve last good cached snapshots on failure.
            cliAvailable = (try? bridge.resolveCLIURL()) != nil
            lastError = error.localizedDescription
            onSnapshotsUpdated?()
        }
    }

    public func setNumberMode(_ mode: NumberMode) async {
        await applyConfigMutation(key: "number_mode", value: mode.rawValue) { cfg in
            cfg.numberMode = mode
        }
    }

    public func setTheme(_ theme: ThemeMode) async {
        await applyConfigMutation(key: "theme", value: theme.rawValue) { cfg in
            cfg.theme = theme
        }
    }

    public func setPlacement(_ placement: NotchPlacement) async {
        await applyConfigMutation(key: "placement", value: placement.rawValue) { cfg in
            cfg.placement = placement
        }
    }

    public func setRefreshMinutes(_ minutes: Int) async {
        await applyConfigMutation(key: "refresh_minutes", value: "\(minutes)") { cfg in
            cfg.refreshMinutes = minutes
        }
    }

    public func setHoverToExpand(_ enabled: Bool) async {
        await applyConfigMutation(key: "hover_to_expand", value: enabled ? "true" : "false") { cfg in
            cfg.hoverToExpand = enabled
        }
    }

    public func setHideInFullscreen(_ enabled: Bool) async {
        await applyConfigMutation(key: "hide_in_fullscreen", value: enabled ? "true" : "false") { cfg in
            cfg.hideInFullscreen = enabled
        }
    }

    public func setLaunchAtLogin(_ enabled: Bool) async {
        do {
            try LaunchAgentManager.sync(enabled: enabled)
        } catch {
            lastError = error.localizedDescription
        }
        await applyConfigMutation(key: "launch_at_login", value: enabled ? "true" : "false") { cfg in
            cfg.launchAtLogin = enabled
        }
    }

    public func setNineRouterURL(_ url: String) async {
        let trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("http://") || trimmed.hasPrefix("https://") else {
            lastError = "9Router URL must start with http:// or https://"
            return
        }
        await applyConfigMutation(key: "nine_router_url", value: trimmed) { cfg in
            cfg.nineRouterUrl = trimmed
        }
    }

    public func toggleProvider(slug: String, field: ProviderToggleField, value: Bool) async {
        let previousConfig = config
        isMutatingConfig = true
        defer { isMutatingConfig = false }

        var updated = config
        if let idx = updated.providers.firstIndex(where: { $0.id.slug == slug }) {
            switch field {
            case .enabled:
                updated.providers[idx].enabled = value
            case .notch:
                updated.providers[idx].showInNotch = value
            }
        }
        config = updated
        syncProviderFlagsFromConfig()
        onConfigUpdated?(updated)

        do {
            let authoritative = try await bridge.toggleProvider(
                slug: slug,
                field: field,
                value: value
            )
            config = authoritative
            syncProviderFlagsFromConfig()
            lastError = nil
            onConfigUpdated?(authoritative)
            if field == .enabled {
                await refreshSnapshots()
            } else {
                onSnapshotsUpdated?()
            }
        } catch {
            config = previousConfig
            syncProviderFlagsFromConfig()
            lastError = error.localizedDescription
            onConfigUpdated?(previousConfig)
        }
    }

    public func runDoctor() async {
        do {
            doctorReport = try await bridge.runDoctor()
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
    }

    public func selectAccount(provider: ProviderID, index: Int) {
        selectedAccountIndices[provider] = index
    }

    public func activeAccount(for snapshot: ProviderSnapshot) -> AccountSnapshot? {
        if let chosen = selectedAccountIndices[snapshot.provider],
           snapshot.accounts.indices.contains(chosen)
        {
            return snapshot.accounts[chosen]
        }
        return snapshot.activeAccount
    }

    public func sparklinePoints(for provider: ProviderID) -> [Double] {
        sparklineHistory[provider] ?? []
    }

    public func notchMenuSummaries(limit: Int = 3) -> [NotchMenuSummary] {
        var result: [NotchMenuSummary] = []
        let mode = config.numberMode

        for pref in config.providers where pref.enabled && pref.showInNotch {
            guard let snap = snapshots.first(where: { $0.provider == pref.id }),
                  let account = activeAccount(for: snap)
            else {
                continue
            }

            let primaryWindow: QuotaWindow? = pref.pinnedWindows
                .compactMap { kind in account.windows.first(where: { $0.kind == kind }) }
                .first ?? account.windows.first

            guard let window = primaryWindow else { continue }
            let pct = Int(window.displayPercent(mode: mode).rounded())
            result.append(
                NotchMenuSummary(
                    provider: pref.id,
                    shortCode: pref.id.shortCode,
                    percentText: "\(pct)%",
                    health: window.health
                )
            )
            if result.count >= limit {
                break
            }
        }
        return result
    }

    private func recordSparklinesAndCheckAlerts(_ snaps: [ProviderSnapshot]) {
        for snap in snaps {
            guard let account = activeAccount(for: snap),
                  let primary = account.windows.min(by: { $0.remainingPercent < $1.remainingPercent })
            else {
                continue
            }
            let rem = primary.remainingPercent

            var points = sparklineHistory[snap.provider] ?? []
            if let last = points.last, abs(last - rem) < 0.5 {
                // Skip near-identical readings to match ledger compaction behavior.
            } else {
                points.append(rem)
                if points.count > 24 {
                    points.removeFirst(points.count - 24)
                }
                sparklineHistory[snap.provider] = points
            }

            if let prev = previousRemainingPct[snap.provider],
               account.freshness == .current,
               prev > 15.0 && rem <= 15.0
            {
                SkiveNotificationManager.shared.postQuotaAlert(
                    identifier: "low-\(snap.provider.slug)",
                    title: "\(snap.provider.displayName) quota low",
                    body: "\(primary.label) is down to \(Int(rem.rounded()))% left."
                )
            }
            previousRemainingPct[snap.provider] = rem
        }
    }

    private func applyConfigMutation(
        key: String,
        value: String,
        optimisticUpdate: (inout AppConfig) -> Void
    ) async {
        let previous = config
        isMutatingConfig = true
        defer { isMutatingConfig = false }

        var draft = config
        optimisticUpdate(&draft)
        config = draft
        syncProviderFlagsFromConfig()
        onConfigUpdated?(draft)
        onSnapshotsUpdated?()

        do {
            let authoritative = try await bridge.setConfig(key: key, value: value)
            config = authoritative
            syncProviderFlagsFromConfig()
            lastError = nil
            onConfigUpdated?(authoritative)
            onSnapshotsUpdated?()
        } catch {
            config = previous
            syncProviderFlagsFromConfig()
            lastError = error.localizedDescription
            onConfigUpdated?(previous)
            onSnapshotsUpdated?()
        }
    }

    private func syncProviderFlagsFromConfig() {
        var updated = providers
        for idx in updated.indices {
            let pref = config.providerPref(for: updated[idx].id)
            updated[idx].enabled = pref.enabled
            updated[idx].showInNotch = pref.showInNotch
            updated[idx].pinnedWindows = pref.pinnedWindows
        }
        providers = updated
    }

    private static func fallbackDescriptors(from cfg: AppConfig) -> [ProviderDescriptor] {
        ProviderID.allCases.map { id in
            let pref = cfg.providerPref(for: id)
            return ProviderDescriptor(
                id: id,
                slug: id.slug,
                displayName: id.displayName,
                shortCode: id.shortCode,
                subtitleHint: id.subtitleHint,
                enabled: pref.enabled,
                showInNotch: pref.showInNotch,
                pinnedWindows: pref.pinnedWindows,
                authDetected: false,
                supportedWindows: id.supportedWindows
            )
        }
    }
}
