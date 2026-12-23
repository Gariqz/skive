import Foundation

public enum LaunchAgentError: LocalizedError, Sendable {
    case homeUnavailable
    case executablePathUnavailable
    case ioFailed(String)

    public var errorDescription: String? {
        switch self {
        case .homeUnavailable:
            return "Could not determine user home directory for LaunchAgents."
        case .executablePathUnavailable:
            return "Could not determine Skive executable path."
        case .ioFailed(let detail):
            return "LaunchAgent update failed: \(detail)"
        }
    }
}

public enum LaunchAgentManager {
    public static let label = "dev.gariqz.skive"
    public static let legacyLabel = "dev.gariqz.brim"

    public static func plistURL(homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        homeDirectory
            .appendingPathComponent("Library", isDirectory: true)
            .appendingPathComponent("LaunchAgents", isDirectory: true)
            .appendingPathComponent("\(label).plist", isDirectory: false)
    }

    public static func legacyPlistURL(homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        homeDirectory
            .appendingPathComponent("Library", isDirectory: true)
            .appendingPathComponent("LaunchAgents", isDirectory: true)
            .appendingPathComponent("\(legacyLabel).plist", isDirectory: false)
    }

    public static func isInstalled(homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser) -> Bool {
        FileManager.default.fileExists(atPath: plistURL(homeDirectory: homeDirectory).path)
    }

    public static func resolvedExecutablePath() -> String? {
        if let bundleExec = Bundle.main.executableURL?.standardizedFileURL.path,
           !bundleExec.isEmpty
        {
            return bundleExec
        }
        if let arg0 = ProcessInfo.processInfo.arguments.first, !arg0.isEmpty {
            return URL(fileURLWithPath: arg0).standardizedFileURL.path
        }
        return nil
    }

    public static func buildPlistXML(executablePath: String) -> String {
        let escaped = escapeXML(executablePath)
        return """
        <?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
        <plist version="1.0">
        <dict>
            <key>Label</key>
            <string>\(label)</string>
            <key>ProgramArguments</key>
            <array>
                <string>\(escaped)</string>
            </array>
            <key>RunAtLoad</key>
            <true/>
            <key>KeepAlive</key>
            <false/>
            <key>ProcessType</key>
            <string>Interactive</string>
        </dict>
        </plist>
        """
    }

    public static func sync(
        enabled: Bool,
        executablePath: String? = resolvedExecutablePath(),
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) throws {
        let fm = FileManager.default
        let legacyURL = legacyPlistURL(homeDirectory: homeDirectory)
        if fm.fileExists(atPath: legacyURL.path) {
            try? fm.removeItem(at: legacyURL)
        }

        let fileURL = plistURL(homeDirectory: homeDirectory)

        if !enabled {
            if fm.fileExists(atPath: fileURL.path) {
                do {
                    try fm.removeItem(at: fileURL)
                } catch {
                    throw LaunchAgentError.ioFailed(error.localizedDescription)
                }
            }
            return
        }

        guard let execPath = executablePath, !execPath.isEmpty else {
            throw LaunchAgentError.executablePathUnavailable
        }

        let dirURL = fileURL.deletingLastPathComponent()
        do {
            try fm.createDirectory(at: dirURL, withIntermediateDirectories: true)
            let xml = buildPlistXML(executablePath: execPath)
            guard let data = xml.data(using: .utf8) else {
                throw LaunchAgentError.ioFailed("UTF-8 encoding error")
            }
            try data.write(to: fileURL, options: .atomic)
        } catch let err as LaunchAgentError {
            throw err
        } catch {
            throw LaunchAgentError.ioFailed(error.localizedDescription)
        }
    }

    private static func escapeXML(_ value: String) -> String {
        value
            .replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&apos;")
    }
}
