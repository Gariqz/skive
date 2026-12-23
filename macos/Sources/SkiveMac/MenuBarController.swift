import AppKit
import Combine

@MainActor
public final class MenuBarController: NSObject {
    private let store: SkiveStore
    private let panelController: FloatingPanelController
    private let onQuit: () -> Void

    private let statusItem: NSStatusItem
    private var trackingArea: NSTrackingArea?
    private var hoverOpenWorkItem: DispatchWorkItem?
    private var refreshTimer: Timer?
    private var refreshIntervalMinutes: Int = 5

    private var storeCancellable: AnyCancellable?
    private var screenObserver: NSObjectProtocol?
    private var appearanceObserver: NSObjectProtocol?
    private var effectiveAppearanceObservation: NSKeyValueObservation?
    private var lastNotchInsetTop: CGFloat = 0

    public init(
        store: SkiveStore,
        panelController: FloatingPanelController,
        onQuit: @escaping () -> Void
    ) {
        self.store = store
        self.panelController = panelController
        self.onQuit = onQuit
        self.statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        super.init()

        configureStatusButton()
        installObservers()
        updateStatusItemDisplay()
        rescheduleRefreshTimer(minutes: store.config.refreshMinutes)
    }

    public func stop() {
        refreshTimer?.invalidate()
        refreshTimer = nil
        hoverOpenWorkItem?.cancel()
        hoverOpenWorkItem = nil
        if let screenObserver {
            NotificationCenter.default.removeObserver(screenObserver)
            self.screenObserver = nil
        }
        if let appearanceObserver {
            DistributedNotificationCenter.default().removeObserver(appearanceObserver)
            self.appearanceObserver = nil
        }
        effectiveAppearanceObservation?.invalidate()
        effectiveAppearanceObservation = nil
    }

    private func configureStatusButton() {
        guard let button = statusItem.button else { return }
        button.image = Self.makeTemplateMarkImage()
        button.imagePosition = .imageLeading
        button.target = self
        button.action = #selector(handleStatusButtonClick(_:))
        button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        button.toolTip = "Skive — AI Quota Monitor"

        updateTrackingArea(on: button)
    }

    private func updateTrackingArea(on button: NSStatusBarButton) {
        if let trackingArea {
            button.removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: button.bounds,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        button.addTrackingArea(area)
        trackingArea = area
    }

    @objc private func handleStatusButtonClick(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            showContextMenu(from: sender)
            return
        }
        panelController.toggle(anchorFrame: currentButtonScreenFrame())
    }

    @objc public func mouseEntered(with event: NSEvent) {
        guard store.config.hoverToExpand, !panelController.isVisible else { return }
        hoverOpenWorkItem?.cancel()
        let item = DispatchWorkItem { [weak self] in
            Task { @MainActor [weak self] in
                guard let self, self.store.config.hoverToExpand, !self.panelController.isVisible else {
                    return
                }
                self.panelController.show(anchorFrame: self.currentButtonScreenFrame())
            }
        }
        hoverOpenWorkItem = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.28, execute: item)
    }

    @objc public func mouseExited(with event: NSEvent) {
        hoverOpenWorkItem?.cancel()
        hoverOpenWorkItem = nil
    }

    private func showContextMenu(from button: NSStatusBarButton) {
        let menu = NSMenu(title: "Skive")

        let toggleTitle = panelController.isVisible ? "Hide Skive" : "Open Skive"
        let openItem = NSMenuItem(
            title: toggleTitle,
            action: #selector(menuTogglePanel),
            keyEquivalent: ""
        )
        openItem.target = self
        menu.addItem(openItem)

        let refreshItem = NSMenuItem(
            title: "Refresh",
            action: #selector(menuRefresh),
            keyEquivalent: "r"
        )
        refreshItem.target = self
        menu.addItem(refreshItem)

        let settingsItem = NSMenuItem(
            title: "Settings…",
            action: #selector(menuSettings),
            keyEquivalent: ","
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: "Quit Skive",
            action: #selector(menuQuit),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)

        statusItem.menu = menu
        button.performClick(nil)
        statusItem.menu = nil
    }

    @objc private func menuTogglePanel() {
        panelController.toggle(anchorFrame: currentButtonScreenFrame())
    }

    @objc private func menuRefresh() {
        Task {
            await store.refreshSnapshots()
        }
    }

    @objc private func menuSettings() {
        panelController.show(anchorFrame: currentButtonScreenFrame(), tab: .settings)
    }

    @objc private func menuQuit() {
        onQuit()
    }

    private func installObservers() {
        storeCancellable = store.objectWillChange.sink { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.updateStatusItemDisplay()
                if self.store.config.refreshMinutes != self.refreshIntervalMinutes {
                    self.rescheduleRefreshTimer(minutes: self.store.config.refreshMinutes)
                }
            }
        }

        lastNotchInsetTop = NSScreen.main?.safeAreaInsets.top ?? 0
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                let newInset = NSScreen.main?.safeAreaInsets.top ?? 0
                if newInset != self.lastNotchInsetTop {
                    self.lastNotchInsetTop = newInset
                }
                self.panelController.repositionIfVisible()
            }
        }

        appearanceObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("AppleInterfaceThemeChangedNotification"),
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.updateStatusItemDisplay()
                self?.panelController.repositionIfVisible()
            }
        }

        effectiveAppearanceObservation = NSApp.observe(
            \.effectiveAppearance,
            options: [.new]
        ) { [weak self] _, _ in
            Task { @MainActor [weak self] in
                self?.updateStatusItemDisplay()
            }
        }
    }

    private func rescheduleRefreshTimer(minutes: Int) {
        refreshIntervalMinutes = max(1, minutes)
        refreshTimer?.invalidate()
        let interval = TimeInterval(refreshIntervalMinutes * 60)
        refreshTimer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                await self?.store.refreshSnapshots()
            }
        }
        refreshTimer?.tolerance = min(15.0, interval * 0.1)
    }

    private func updateStatusItemDisplay() {
        guard let button = statusItem.button else { return }
        let summaries = store.notchMenuSummaries(limit: 3)

        if summaries.isEmpty {
            button.title = ""
            button.attributedTitle = NSAttributedString(string: "")
            button.image = Self.makeTemplateMarkImage()
            button.imagePosition = .imageOnly
            return
        }

        button.image = Self.makeTemplateMarkImage()
        button.imagePosition = .imageLeading

        let isDarkMenuBar = button.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let primaryColor: NSColor = isDarkMenuBar ? .white : .labelColor
        let secondaryColor: NSColor = isDarkMenuBar
            ? NSColor.white.withAlphaComponent(0.62)
            : NSColor.secondaryLabelColor

        let font = NSFont.monospacedDigitSystemFont(ofSize: 11.5, weight: .semibold)
        let codeFont = NSFont.systemFont(ofSize: 10.5, weight: .medium)
        let result = NSMutableAttributedString(string: " ")

        for (index, item) in summaries.enumerated() {
            if index > 0 {
                result.append(
                    NSAttributedString(
                        string: " · ",
                        attributes: [.font: codeFont, .foregroundColor: secondaryColor]
                    )
                )
            }
            result.append(
                NSAttributedString(
                    string: "\(item.shortCode) ",
                    attributes: [.font: codeFont, .foregroundColor: secondaryColor]
                )
            )
            result.append(
                NSAttributedString(
                    string: item.percentText,
                    attributes: [.font: font, .foregroundColor: statusColor(item.health, fallback: primaryColor)]
                )
            )
        }

        button.attributedTitle = result
    }

    private func statusColor(_ health: QuotaHealth, fallback: NSColor) -> NSColor {
        switch health {
        case .healthy:
            return fallback
        case .caution:
            return NSColor.systemOrange
        case .critical:
            return NSColor.systemRed
        }
    }

    private func currentButtonScreenFrame() -> NSRect? {
        guard let button = statusItem.button, let window = button.window else {
            return nil
        }
        let inWindow = button.convert(button.bounds, to: nil)
        return window.convertToScreen(inWindow)
    }

    /// Crisp 16x16 template vector mark: Skive diagonal-bevel edge + 3 calibrated gauge ticks.
    public static func makeTemplateMarkImage() -> NSImage {
        let size = NSSize(width: 16, height: 16)
        let image = NSImage(size: size, flipped: true) { _ in
            let s: CGFloat = 16.0 / 64.0

            // Top diagonal-bevel bar (skived chamfer plane)
            let bevel = NSBezierPath()
            bevel.move(to: NSPoint(x: 9 * s, y: 24 * s))
            bevel.line(to: NSPoint(x: 55 * s, y: 12 * s))
            bevel.line(to: NSPoint(x: 55 * s, y: 19 * s))
            bevel.line(to: NSPoint(x: 9 * s, y: 31 * s))
            bevel.close()
            NSColor.black.setFill()
            bevel.fill()

            // 3 calibrated gauge ticks flush to y=54 beneath the beveled edge
            let t1 = NSBezierPath(
                roundedRect: NSRect(x: 13 * s, y: 35 * s, width: 8.5 * s, height: 19 * s),
                xRadius: 2.5 * s,
                yRadius: 2.5 * s
            )
            NSColor.black.withAlphaComponent(0.92).setFill()
            t1.fill()

            let t2 = NSBezierPath(
                roundedRect: NSRect(x: 27.75 * s, y: 31 * s, width: 8.5 * s, height: 23 * s),
                xRadius: 2.5 * s,
                yRadius: 2.5 * s
            )
            NSColor.black.setFill()
            t2.fill()

            let t3 = NSBezierPath(
                roundedRect: NSRect(x: 42.5 * s, y: 27 * s, width: 8.5 * s, height: 27 * s),
                xRadius: 2.5 * s,
                yRadius: 2.5 * s
            )
            NSColor.black.withAlphaComponent(0.68).setFill()
            t3.fill()

            return true
        }
        image.isTemplate = true
        return image
    }
}
