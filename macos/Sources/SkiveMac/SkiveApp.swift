import AppKit

@MainActor
public final class SkiveAppDelegate: NSObject, NSApplicationDelegate {
    private var store: SkiveStore?
    private var panelController: FloatingPanelController?
    private var menuBarController: MenuBarController?

    public func applicationDidFinishLaunching(_ notification: Notification) {
        SkiveNotificationManager.shared.requestAuthorizationIfNeeded()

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
