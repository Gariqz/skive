import AppKit

@MainActor
public final class SkiveAppDelegate: NSObject, NSApplicationDelegate {
    private var store: SkiveStore?
    private var panelController: FloatingPanelController?
    private var menuBarController: MenuBarController?

    public func applicationDidFinishLaunching(_ notification: Notification) {
        let env = ProcessInfo.processInfo.environment
        let noPrompts = env["SKIVE_BENCH_NO_PROMPTS"] == "1"
        let benchExpand = env["SKIVE_BENCH_EXPAND"] == "1"

        if !noPrompts {
            SkiveNotificationManager.shared.requestAuthorizationIfNeeded()
        }

        let store = SkiveStore()
        let panel = FloatingPanelController(
            store: store,
            onQuit: {
                NSApp.terminate(nil)
            }
        )
        let menuBar = MenuBarController(
            store: store,
            panelController: panel,
            onQuit: {
                NSApp.terminate(nil)
            }
        )

        self.store = store
        self.panelController = panel
        self.menuBarController = menuBar

        panel.showStartupSplash()

        if benchExpand {
            DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) { [weak panel] in
                panel?.show(anchorFrame: nil)
            }
        }

        Task {
            await store.bootstrap()
        }
    }

    public func applicationWillTerminate(_ notification: Notification) {
        menuBarController?.stop()
    }

    public func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}

@main
public enum SkiveApp {
    @MainActor
    public static func main() {
        let app = NSApplication.shared
        let delegate = SkiveAppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        app.run()
    }
}
