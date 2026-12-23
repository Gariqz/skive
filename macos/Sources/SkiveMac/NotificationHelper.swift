import Foundation
#if canImport(UserNotifications)
import UserNotifications
#endif

@MainActor
public final class SkiveNotificationManager {
    public static let shared = SkiveNotificationManager()

    private var didRequestAuth = false
    private var lastSentByKey: [String: Date] = [:]

    private init() {}

    private var isBundledApp: Bool {
        Bundle.main.bundleURL.pathExtension == "app" && Bundle.main.bundleIdentifier != nil
    }

    public func requestAuthorizationIfNeeded() {
        #if canImport(UserNotifications)
        guard isBundledApp, !didRequestAuth else { return }
        didRequestAuth = true
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
        #endif
    }

    public func postQuotaAlert(
        identifier: String,
        title: String,
        body: String,
        cooldownSeconds: TimeInterval = 1800
    ) {
        #if canImport(UserNotifications)
        guard isBundledApp else { return }
        let now = Date()
        if let prev = lastSentByKey[identifier], now.timeIntervalSince(prev) < cooldownSeconds {
            return
        }
        lastSentByKey[identifier] = now

        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default

        let request = UNNotificationRequest(
            identifier: "dev.gariqz.skive.\(identifier)",
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(request) { _ in }
        #endif
    }
}
