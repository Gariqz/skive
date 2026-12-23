import Foundation

public enum NumberMode: String, Codable, CaseIterable, Sendable, Equatable {
    case left
    case used

    public var label: String {
        switch self {
        case .left: return "Left"
        case .used: return "Used"
        }
    }
}

public enum ThemeMode: String, Codable, CaseIterable, Sendable, Equatable {
    case dark
    case light
    case system

    public var label: String {
        switch self {
        case .dark: return "Dark"
        case .light: return "Light"
        case .system: return "System"
        }
    }
}

public enum NotchPlacement: String, Codable, CaseIterable, Sendable, Equatable {
    case notchTopCenter = "notch_top_center"
    case belowBarCenter = "below_bar_center"
    case topRight = "top_right"
    case topLeft = "top_left"

    public var label: String {
        switch self {
        case .notchTopCenter: return "Notch"
        case .belowBarCenter: return "Below bar"
        case .topRight: return "Top right"
        case .topLeft: return "Top left"
        }
    }
}

public enum QuotaKind: String, Codable, CaseIterable, Hashable, Sendable {
    case session5h = "session5h"
    case weekly7d = "weekly7d"
    case argonWeekly = "argon_weekly"
    case claudePool5h = "claude_pool5h"
    case claudePoolWeekly = "claude_pool_weekly"
    case sonnetWeekly = "sonnet_weekly"
    case fableWeekly = "fable_weekly"
    case spark5h = "spark5h"
    case sparkWeekly = "spark_weekly"
    case credits = "credits"
    case extraUsage = "extra_usage"
    case daily = "daily"
    case webSearches = "web_searches"
    case balance = "balance"

    public var label: String {
        switch self {
        case .session5h: return "Session 5h"
        case .weekly7d: return "Weekly"
        case .argonWeekly: return "Argon Weekly"
        case .claudePool5h: return "Claude 5h"
        case .claudePoolWeekly: return "Claude Weekly"
        case .sonnetWeekly: return "Sonnet Weekly"
        case .fableWeekly: return "Fable Weekly"
        case .spark5h: return "Spark 5h"
        case .sparkWeekly: return "Spark Weekly"
        case .credits: return "Credits"
        case .extraUsage: return "Extra usage"
        case .daily: return "Daily"
        case .webSearches: return "Web searches"
        case .balance: return "Credit balance"
        }
    }

    public var shortLabel: String {
        switch self {
        case .session5h: return "5h"
        case .weekly7d: return "7d"
        case .argonWeekly: return "Arg"
        case .claudePool5h: return "C5h"
        case .claudePoolWeekly: return "C7d"
        case .sonnetWeekly: return "Son"
        case .fableWeekly: return "Fab"
        case .spark5h: return "S5h"
        case .sparkWeekly: return "S7d"
        case .credits: return "Cr"
        case .extraUsage: return "Ext"
        case .daily: return "1d"
        case .webSearches: return "Web"
        case .balance: return "Bal"
        }
    }

    public var windowSeconds: UInt64 {
        switch self {
        case .session5h, .claudePool5h, .spark5h:
            return 5 * 3600
        case .daily:
            return 24 * 3600
        case .weekly7d, .argonWeekly, .claudePoolWeekly, .sonnetWeekly, .fableWeekly, .sparkWeekly:
            return 7 * 86400
        case .credits, .extraUsage, .webSearches, .balance:
            return 30 * 86400
        }
    }

    public var isSessionPaced: Bool {
        windowSeconds <= 24 * 3600
    }
}

public enum ProviderID: String, Codable, CaseIterable, Identifiable, Hashable, Sendable {
    case antigravity = "antigravity"
    case claudeCode = "claude_code"
    case codex = "codex"
    case gitHubCopilot = "git_hub_copilot"
    case cursor = "cursor"
    case kiro = "kiro"
    case zai = "zai"
    case grok = "grok"
    case devin = "devin"
    case commandCode = "command_code"
    case tokenHarbor = "token_harbor"
    case openRouter = "open_router"
    case geminiCli = "gemini_cli"
    case nineRouter = "nine_router"
    case localActivity = "local_activity"

    public var id: String { slug }

    /// Canonical CLI/asset slug matching `ProviderId::slug()` in `skive-core`.
    public var slug: String {
        switch self {
        case .antigravity: return "antigravity"
        case .nineRouter: return "nine_router"
        case .claudeCode: return "claude_code"
        case .codex: return "codex"
        case .cursor: return "cursor"
        case .gitHubCopilot: return "github_copilot"
        case .kiro: return "kiro"
        case .zai: return "zai"
        case .grok: return "grok"
        case .devin: return "devin"
        case .commandCode: return "command_code"
        case .tokenHarbor: return "token_harbor"
        case .localActivity: return "local_activity"
        case .openRouter: return "openrouter"
        case .geminiCli: return "gemini_cli"
        }
    }

    public var displayName: String {
        switch self {
        case .antigravity: return "Antigravity"
        case .nineRouter: return "9Router"
        case .claudeCode: return "Claude Code"
        case .codex: return "Codex"
        case .cursor: return "Cursor"
        case .gitHubCopilot: return "GitHub Copilot"
        case .kiro: return "Kiro"
        case .zai: return "Z.ai"
        case .grok: return "Grok"
        case .devin: return "Devin"
        case .commandCode: return "Command Code"
        case .tokenHarbor: return "Token Harbor"
        case .localActivity: return "Local Activity"
        case .openRouter: return "OpenRouter"
        case .geminiCli: return "Gemini CLI"
        }
    }

    public var shortCode: String {
        switch self {
        case .antigravity: return "AG"
        case .nineRouter: return "9R"
        case .claudeCode: return "CC"
        case .codex: return "CX"
        case .cursor: return "CR"
        case .gitHubCopilot: return "GH"
        case .kiro: return "KR"
        case .zai: return "ZA"
        case .grok: return "GK"
        case .devin: return "DV"
        case .commandCode: return "CM"
        case .tokenHarbor: return "TH"
        case .localActivity: return "LA"
        case .openRouter: return "OR"
        case .geminiCli: return "GC"
        }
    }

    public var subtitleHint: String {
        switch self {
        case .antigravity: return "Gemini 5h/Weekly, Argon Weekly, Claude pool"
        case .nineRouter: return "Local 9Router proxy pools & model health"
        case .claudeCode: return "Session, Weekly, Sonnet, Fable & extra usage"
        case .codex: return "Session, Weekly, Spark limits & credits"
        case .cursor: return "Total, Auto, API & personal on-demand spend"
        case .gitHubCopilot: return "Premium credits, chat & completions"
        case .kiro: return "Credits, free trial & overage spend"
        case .zai: return "GLM session, weekly & web search limits"
        case .grok: return "Weekly quota via Grok CLI"
        case .devin: return "Daily & weekly ACU quota"
        case .commandCode: return "5h session & weekly limits"
        case .tokenHarbor: return "Weekly pass & free models allowance"
        case .localActivity: return "Local Claude, Codex, OpenCode & Hermes activity"
        case .openRouter: return "Credit balance, daily & weekly API spend"
        case .geminiCli: return "Gemini CLI OAuth daily/weekly quota"
        }
    }

    public var supportedWindows: [QuotaKind] {
        switch self {
        case .antigravity:
            return [.session5h, .weekly7d, .argonWeekly, .claudePool5h, .claudePoolWeekly]
        case .nineRouter:
            return [.session5h, .weekly7d]
        case .claudeCode:
            return [.session5h, .weekly7d, .sonnetWeekly, .fableWeekly, .extraUsage]
        case .codex:
            return [.session5h, .weekly7d, .spark5h, .sparkWeekly, .credits]
        case .cursor:
            return [.weekly7d, .extraUsage]
        case .gitHubCopilot:
            return [.credits, .weekly7d]
        case .kiro:
            return [.credits, .extraUsage]
        case .zai:
            return [.session5h, .daily, .weekly7d, .webSearches]
        case .grok:
            return [.weekly7d]
        case .devin:
            return [.daily, .weekly7d]
        case .commandCode:
            return [.session5h, .weekly7d]
        case .tokenHarbor:
            return [.weekly7d]
        case .localActivity:
            return [.daily]
        case .openRouter:
            return [.balance, .daily, .weekly7d]
        case .geminiCli:
            return [.session5h, .weekly7d]
        }
    }

    public init?(anyIdentifier raw: String) {
        let norm = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: "-", with: "_")
        if let direct = ProviderID(rawValue: norm) {
            self = direct
            return
        }
        if let bySlug = ProviderID.allCases.first(where: { $0.slug == norm }) {
            self = bySlug
            return
        }
        return nil
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        guard let parsed = ProviderID(anyIdentifier: raw) else {
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unknown ProviderID '\(raw)'"
            )
        }
        self = parsed
    }
}

public enum QuotaHealth: String, Sendable, Equatable {
    case healthy
    case caution
    case critical
}

public struct QuotaWindow: Codable, Equatable, Sendable, Identifiable {
    public var kind: QuotaKind
    public var label: String
    public var shortLabel: String
    public var usedPercent: Double
    public var resetsAt: Date?
    public var windowSecs: UInt64
    public var extraDetail: String?

    public var id: String { "\(kind.rawValue)-\(label)" }

    public enum CodingKeys: String, CodingKey {
        case kind
        case label
        case shortLabel = "short_label"
        case usedPercent = "used_percent"
        case resetsAt = "resets_at"
        case windowSecs = "window_secs"
        case extraDetail = "extra_detail"
    }

    public init(
        kind: QuotaKind,
        label: String? = nil,
        shortLabel: String? = nil,
        usedPercent: Double,
        resetsAt: Date? = nil,
        windowSecs: UInt64? = nil,
        extraDetail: String? = nil
    ) {
        self.kind = kind
        self.label = label ?? kind.label
        self.shortLabel = shortLabel ?? kind.shortLabel
        self.usedPercent = min(max(usedPercent, 0), 100)
        self.resetsAt = resetsAt
        self.windowSecs = windowSecs ?? kind.windowSeconds
        self.extraDetail = extraDetail
    }

    public var remainingPercent: Double {
        min(max(100.0 - usedPercent, 0.0), 100.0)
    }

    public func displayPercent(mode: NumberMode) -> Double {
        switch mode {
        case .left:
            return remainingPercent
        case .used:
            return min(max(usedPercent, 0.0), 100.0)
        }
    }

    public var health: QuotaHealth {
        let left = remainingPercent
        if left > 50.0 {
            return .healthy
        } else if left > 20.0 {
            return .caution
        } else {
            return .critical
        }
    }

    public func elapsedFraction(now: Date) -> Double? {
        guard let reset = resetsAt, windowSecs > 0 else {
            return nil
        }
        let total = Double(windowSecs)
        let start = reset.addingTimeInterval(-total)
        if now < start { return 0.0 }
        if now >= reset { return 1.0 }
        let elapsed = now.timeIntervalSince(start)
        return min(max(elapsed / total, 0.0), 1.0)
    }

    public func paceTickFraction(mode: NumberMode, now: Date) -> Double? {
        guard let elapsed = elapsedFraction(now: now) else {
            return nil
        }
        switch mode {
        case .left:
            return min(max(1.0 - elapsed, 0.0), 1.0)
        case .used:
            return min(max(elapsed, 0.0), 1.0)
        }
    }

    public func paceExhaustionSeconds(now: Date) -> TimeInterval? {
        guard kind.isSessionPaced, windowSecs > 0, let reset = resetsAt else {
            return nil
        }
        if now >= reset { return nil }
        if usedPercent < 5.0 || usedPercent >= 100.0 { return nil }

        let total = Double(windowSecs)
        let start = reset.addingTimeInterval(-total)
        let elapsedSecs = now.timeIntervalSince(start)
        if elapsedSecs < 60.0 { return nil }

        let ratePerSec = usedPercent / elapsedSecs
        guard ratePerSec > 0 else { return nil }

        let secsToExhaust = remainingPercent / ratePerSec
        let secsToReset = reset.timeIntervalSince(now)
        if secsToExhaust < secsToReset && secsToExhaust >= 1.0 {
            return secsToExhaust.rounded()
        }
        return nil
    }

    public func formattedResetLine(now: Date) -> String {
        SkiveFormatting.resetLine(resetsAt: resetsAt, now: now)
    }
}

public enum FreshnessState: Codable, Equatable, Sendable {
    case current
    case stale(reason: String)
    case rateLimited(retryAt: Date?)
    case authRequired(message: String)
    case unavailable(reason: String)
    case notConfigured(hint: String)

    private enum CodingKeys: String, CodingKey {
        case state
        case reason
        case retryAt = "retry_at"
        case message
        case hint
    }

    private enum StateKind: String, Codable {
        case current
        case stale
        case rateLimited = "rate_limited"
        case authRequired = "auth_required"
        case unavailable
        case notConfigured = "not_configured"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let state = try container.decode(StateKind.self, forKey: .state)
        switch state {
        case .current:
            self = .current
        case .stale:
            let reason = try container.decode(String.self, forKey: .reason)
            self = .stale(reason: reason)
        case .rateLimited:
            let retryAt = try container.decodeIfPresent(Date.self, forKey: .retryAt)
            self = .rateLimited(retryAt: retryAt)
        case .authRequired:
            let message = try container.decode(String.self, forKey: .message)
            self = .authRequired(message: message)
        case .unavailable:
            let reason = try container.decode(String.self, forKey: .reason)
            self = .unavailable(reason: reason)
        case .notConfigured:
            let hint = try container.decode(String.self, forKey: .hint)
            self = .notConfigured(hint: hint)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .current:
            try container.encode(StateKind.current, forKey: .state)
        case .stale(let reason):
            try container.encode(StateKind.stale, forKey: .state)
            try container.encode(reason, forKey: .reason)
        case .rateLimited(let retryAt):
            try container.encode(StateKind.rateLimited, forKey: .state)
            try container.encodeIfPresent(retryAt, forKey: .retryAt)
        case .authRequired(let message):
            try container.encode(StateKind.authRequired, forKey: .state)
            try container.encode(message, forKey: .message)
        case .unavailable(let reason):
            try container.encode(StateKind.unavailable, forKey: .state)
            try container.encode(reason, forKey: .reason)
        case .notConfigured(let hint):
            try container.encode(StateKind.notConfigured, forKey: .state)
            try container.encode(hint, forKey: .hint)
        }
    }

    public var badgeLabel: String {
        switch self {
        case .current: return "Live"
        case .stale: return "Stale"
        case .rateLimited: return "Rate limited"
        case .authRequired: return "Sign in"
        case .unavailable: return "Offline"
        case .notConfigured: return "Setup"
        }
    }

    public var detailMessage: String? {
        switch self {
        case .current:
            return nil
        case .stale(let reason):
            return reason
        case .rateLimited(let retryAt):
            if let retryAt {
                return "Retry \(SkiveFormatting.clockTime(retryAt))"
            }
            return "Rate limited — cooling down"
        case .authRequired(let message):
            return message
        case .unavailable(let reason):
            return reason
        case .notConfigured(let hint):
            return hint
        }
    }

    public var isAlert: Bool {
        switch self {
        case .current:
            return false
        case .stale, .rateLimited, .authRequired, .unavailable, .notConfigured:
            return true
        }
    }
}

public struct AccountSnapshot: Codable, Equatable, Sendable, Identifiable {
    public var accountId: String
    public var accountLabel: String
    public var planName: String?
    public var windows: [QuotaWindow]
    public var fetchedAt: Date?
    public var freshness: FreshnessState

    public var id: String { accountId }

    public enum CodingKeys: String, CodingKey {
        case accountId = "account_id"
        case accountLabel = "account_label"
        case planName = "plan_name"
        case windows
        case fetchedAt = "fetched_at"
        case freshness
    }
}

public struct ProviderSnapshot: Codable, Equatable, Sendable, Identifiable {
    public var provider: ProviderID
    public var accounts: [AccountSnapshot]
    public var activeAccountIdx: Int
    public var refreshing: Bool

    public var id: ProviderID { provider }

    public enum CodingKeys: String, CodingKey {
        case provider
        case accounts
        case activeAccountIdx = "active_account_idx"
        case refreshing
    }

    public var activeAccount: AccountSnapshot? {
        if accounts.indices.contains(activeAccountIdx) {
            return accounts[activeAccountIdx]
        }
        return accounts.first
    }
}

public struct ProviderPref: Codable, Equatable, Sendable, Identifiable {
    public var id: ProviderID
    public var enabled: Bool
    public var showInNotch: Bool
    public var pinnedWindows: [QuotaKind]

    public enum CodingKeys: String, CodingKey {
        case id
        case enabled
        case showInNotch = "show_in_notch"
        case pinnedWindows = "pinned_windows"
    }

    public static func defaultFor(_ id: ProviderID) -> ProviderPref {
        switch id {
        case .antigravity:
            return ProviderPref(
                id: id,
                enabled: true,
                showInNotch: true,
                pinnedWindows: [.session5h, .weekly7d]
            )
        case .claudeCode, .codex, .gitHubCopilot:
            return ProviderPref(
                id: id,
                enabled: true,
                showInNotch: id == .claudeCode || id == .codex,
                pinnedWindows: Array(id.supportedWindows.prefix(2))
            )
        default:
            return ProviderPref(
                id: id,
                enabled: false,
                showInNotch: false,
                pinnedWindows: Array(id.supportedWindows.prefix(2))
            )
        }
    }
}

public struct AppConfig: Codable, Equatable, Sendable {
    public var numberMode: NumberMode
    public var theme: ThemeMode
    public var placement: NotchPlacement
    public var offsetX: Int
    public var offsetY: Int
    public var refreshMinutes: Int
    public var hoverToExpand: Bool
    public var hideInFullscreen: Bool
    public var launchAtLogin: Bool
    public var nineRouterUrl: String
    public var providers: [ProviderPref]

    public enum CodingKeys: String, CodingKey {
        case numberMode = "number_mode"
        case theme
        case placement
        case offsetX = "offset_x"
        case offsetY = "offset_y"
        case refreshMinutes = "refresh_minutes"
        case hoverToExpand = "hover_to_expand"
        case hideInFullscreen = "hide_in_fullscreen"
        case launchAtLogin = "launch_at_login"
        case nineRouterUrl = "nine_router_url"
        case providers
    }

    public static let `default` = AppConfig(
        numberMode: .left,
        theme: .dark,
        placement: .notchTopCenter,
        offsetX: 0,
        offsetY: 0,
        refreshMinutes: 5,
        hoverToExpand: true,
        hideInFullscreen: true,
        launchAtLogin: false,
        nineRouterUrl: "http://127.0.0.1:20128",
        providers: ProviderID.allCases.map(ProviderPref.defaultFor)
    )

    public func providerPref(for id: ProviderID) -> ProviderPref {
        providers.first(where: { $0.id == id }) ?? ProviderPref.defaultFor(id)
    }
}

public enum TaskWeight: String, Codable, CaseIterable, Sendable {
    case light
    case medium
    case heavy
}

public struct BestPoolRecommendation: Codable, Equatable, Sendable {
    public var provider: ProviderID
    public var displayName: String
    public var windowLabel: String
    public var remainingPercent: Double
    public var score: Double
    public var reason: String
    public var switchHint: String

    public enum CodingKeys: String, CodingKey {
        case provider
        case displayName = "display_name"
        case windowLabel = "window_label"
        case remainingPercent = "remaining_percent"
        case score
        case reason
        case switchHint = "switch_hint"
    }
}

public struct AdvisorResponse: Codable, Equatable, Sendable {
    public var generatedAt: Date
    public var taskWeight: TaskWeight
    public var bestPool: BestPoolRecommendation?
    public var ranked: [BestPoolRecommendation]

    public enum CodingKeys: String, CodingKey {
        case generatedAt = "generated_at"
        case taskWeight = "task_weight"
        case bestPool = "best_pool"
        case ranked
    }
}

public struct StatusProviderSummary: Codable, Equatable, Sendable {
    public var slug: String
    public var shortCode: String
    public var displayName: String
    public var windowLabel: String?
    public var remainingPct: Double?
    public var resetsAt: Date?
    public var health: String
    public var freshness: String
    public var depletionEtaMins: Int?

    public enum CodingKeys: String, CodingKey {
        case slug
        case shortCode = "short_code"
        case displayName = "display_name"
        case windowLabel = "window_label"
        case remainingPct = "remaining_pct"
        case resetsAt = "resets_at"
        case health
        case freshness
        case depletionEtaMins = "depletion_eta_mins"
    }
}

public struct StatusCachePayload: Codable, Equatable, Sendable {
    public var schemaVersion: Int
    public var updatedAt: Date
    public var bestPool: BestPoolRecommendation?
    public var providers: [StatusProviderSummary]

    public enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case updatedAt = "updated_at"
        case bestPool = "best_pool"
        case providers
    }
}

public struct StoredAccountSummary: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var provider: String
    public var label: String
    public var emailDisplay: String?
    public var planName: String?

    public enum CodingKeys: String, CodingKey {
        case id
        case provider
        case label
        case emailDisplay = "email_display"
        case planName = "plan_name"
    }
}

public struct SnapshotResponse: Codable, Equatable, Sendable {
    public var generatedAt: Date
    public var config: AppConfig
    public var snapshots: [ProviderSnapshot]
    public var bestPool: BestPoolRecommendation?

    public enum CodingKeys: String, CodingKey {
        case generatedAt = "generated_at"
        case config
        case snapshots
        case bestPool = "best_pool"
    }
}

public struct ProviderDescriptor: Codable, Equatable, Sendable, Identifiable {
    public var id: ProviderID
    public var slug: String
    public var displayName: String
    public var shortCode: String
    public var subtitleHint: String
    public var enabled: Bool
    public var showInNotch: Bool
    public var pinnedWindows: [QuotaKind]
    public var authDetected: Bool
    public var supportedWindows: [QuotaKind]

    public enum CodingKeys: String, CodingKey {
        case id
        case slug
        case displayName = "display_name"
        case shortCode = "short_code"
        case subtitleHint = "subtitle_hint"
        case enabled
        case showInNotch = "show_in_notch"
        case pinnedWindows = "pinned_windows"
        case authDetected = "auth_detected"
        case supportedWindows = "supported_windows"
    }
}

public struct DoctorProviderStatus: Codable, Equatable, Sendable, Identifiable {
    public var id: ProviderID
    public var slug: String
    public var displayName: String
    public var enabled: Bool
    public var showInNotch: Bool
    public var authDetected: Bool

    public enum CodingKeys: String, CodingKey {
        case id
        case slug
        case displayName = "display_name"
        case enabled
        case showInNotch = "show_in_notch"
        case authDetected = "auth_detected"
    }
}

public struct DoctorReport: Codable, Equatable, Sendable {
    public var version: String
    public var os: String
    public var arch: String
    public var appDataDir: String?
    public var configPath: String?
    public var configExists: Bool
    public var refreshMinutes: Int
    public var detectedCount: Int
    public var enabledCount: Int
    public var providers: [DoctorProviderStatus]

    public enum CodingKeys: String, CodingKey {
        case version
        case os
        case arch
        case appDataDir = "app_data_dir"
        case configPath = "config_path"
        case configExists = "config_exists"
        case refreshMinutes = "refresh_minutes"
        case detectedCount = "detected_count"
        case enabledCount = "enabled_count"
        case providers
    }
}

public enum SkiveJSONCoding {
    public static func makeDecoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let container = try decoder.singleValueContainer()
            let raw = try container.decode(String.self)
            if let date = parseISO8601(raw) {
                return date
            }
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Invalid ISO8601 timestamp: '\(raw)'"
            )
        }
        return decoder
    }

    public static func makeEncoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            let formatted = date.formatted(
                Date.ISO8601FormatStyle(includingFractionalSeconds: true)
            )
            try container.encode(formatted)
        }
        return encoder
    }

    public static func parseISO8601(_ raw: String) -> Date? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let normalized = normalizeFractionalSeconds(trimmed)
        let fracStyle = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
        if let date = try? fracStyle.parse(normalized) {
            return date
        }
        let plainStyle = Date.ISO8601FormatStyle(includingFractionalSeconds: false)
        if let date = try? plainStyle.parse(normalized) {
            return date
        }
        if let date = try? plainStyle.parse(trimmed) {
            return date
        }
        return nil
    }

    /// Normalizes arbitrary sub-second precision (e.g. `.123456789Z` from Rust `chrono`)
    /// to 3-digit millisecond precision for deterministic Foundation parsing.
    static func normalizeFractionalSeconds(_ raw: String) -> String {
        guard let dotIdx = raw.firstIndex(of: ".") else {
            return raw
        }
        let afterDot = raw.index(after: dotIdx)
        var fracEnd = afterDot
        while fracEnd < raw.endIndex && raw[fracEnd].isNumber {
            fracEnd = raw.index(after: fracEnd)
        }
        let digits = raw[afterDot..<fracEnd]
        let prefix = raw[..<dotIdx]
        let suffix = raw[fracEnd...]
        if digits.isEmpty {
            return "\(prefix)\(suffix)"
        }
        let padded = String(digits.prefix(3)).padding(toLength: 3, withPad: "0", startingAt: 0)
        return "\(prefix).\(padded)\(suffix)"
    }
}

public enum SkiveFormatting {
    public static func compactDuration(_ seconds: TimeInterval) -> String {
        let totalSecs = max(0, Int(seconds.rounded(.down)))
        if totalSecs < 60 {
            return "<1m"
        }
        let totalMins = totalSecs / 60
        let days = totalMins / (24 * 60)
        let hours = (totalMins % (24 * 60)) / 60
        let mins = totalMins % 60
        if days > 0 {
            return "\(days)d \(hours)h"
        } else if hours > 0 {
            return String(format: "%dh %02dm", hours, mins)
        } else {
            return "\(mins)m"
        }
    }

    public static func clockTime(_ date: Date, includeWeekday: Bool = false) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = includeWeekday ? "EEE HH:mm" : "HH:mm"
        return formatter.string(from: date)
    }

    public static func resetLine(resetsAt: Date?, now: Date) -> String {
        guard let reset = resetsAt else {
            return "No reset time"
        }
        let delta = reset.timeIntervalSince(now)
        let includeWeekday = delta >= 24 * 3600
        let clock = clockTime(reset, includeWeekday: includeWeekday)
        if delta <= 0 {
            return "Resetting (\(clock))"
        }
        return "Resets in \(compactDuration(delta)) · \(clock)"
    }

    public static func relativeAge(fetchedAt: Date?, now: Date) -> String {
        guard let fetchedAt else {
            return "Never updated"
        }
        let secs = max(0, Int(now.timeIntervalSince(fetchedAt)))
        if secs < 45 {
            return "Updated just now"
        } else if secs < 3600 {
            return "Updated \(secs / 60)m ago"
        } else {
            return "Updated \(secs / 3600)h ago"
        }
    }
}
