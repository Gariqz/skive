import AppKit
import Combine
import SwiftUI

@MainActor
private final class SkivePanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

@MainActor
private final class PanelClockModel: ObservableObject {
    @Published var now = Date()
}

@MainActor
private struct FloatingPanelRootView: View {
    @ObservedObject var store: SkiveStore
    @ObservedObject var clock: PanelClockModel
    let onClose: () -> Void
    let onQuit: () -> Void

    var body: some View {
        LiquidGlassPanelContainer(theme: store.config.theme, cornerRadius: 22) {
            Group {
                switch store.activeTab {
                case .overview:
                    OverviewView(
                        store: store,
                        now: clock.now,
                        onClose: onClose,
                        onQuit: onQuit
                    )
                case .settings:
                    SettingsView(
                        store: store,
                        onBack: {
                            store.activeTab = .overview
                        }
                    )
                }
            }
        }
        .frame(width: 392)
        .fixedSize(horizontal: false, vertical: true)
    }
}

@MainActor
public final class FloatingPanelController: NSObject {
    private let store: SkiveStore
    private let onQuit: () -> Void

    private var panel: SkivePanel?
    private var hostingView: NSHostingView<FloatingPanelRootView>?
    private var clockModel: PanelClockModel?
    private var uiRefreshTimer: Timer?
    private var globalClickMonitor: Any?
    private var localKeyMonitor: Any?
    private var configCancellable: AnyCancellable?
    private var lastAnchorFrame: NSRect?

    private var splashPanel: SkivePanel?

    public private(set) var isVisible: Bool = false

    public init(store: SkiveStore, onQuit: @escaping () -> Void) {
        self.store = store
        self.onQuit = onQuit
        super.init()
    }

    public func toggle(anchorFrame: NSRect?) {
        if isVisible {
            hide()
        } else {
            show(anchorFrame: anchorFrame)
        }
    }

    public func show(anchorFrame: NSRect?, tab: SkiveTab? = nil) {
        if let tab {
            store.activeTab = tab
        }
        lastAnchorFrame = anchorFrame

        if store.config.hideInFullscreen && isFrontScreenInFullscreen(anchorFrame: anchorFrame) {
            return
        }

        let targetScreen = screenForAnchor(anchorFrame)
        let activePanel = ensurePanelAndContent()

        // Measure intrinsic SwiftUI height dynamically so panel wraps tightly
        hostingView?.layoutSubtreeIfNeeded()
        let fittedSize = hostingView?.fittingSize ?? NSSize(width: 392, height: 420)
        let clampedHeight = min(max(fittedSize.height, 210), 600)
        let panelSize = NSSize(width: 392, height: clampedHeight)

        let targetOrigin = Self.computePanelOrigin(
            panelSize: panelSize,
            placement: store.config.placement,
            offsetX: store.config.offsetX,
            offsetY: store.config.offsetY,
            screen: targetScreen,
            anchorFrame: anchorFrame
        )

        let startFrame = NSRect(
            x: targetOrigin.x,
            y: targetOrigin.y + 6,
            width: panelSize.width,
            height: panelSize.height
        )
        let endFrame = NSRect(origin: targetOrigin, size: panelSize)

        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

        if !isVisible {
            if reduceMotion {
                activePanel.alphaValue = 1
                activePanel.setFrame(endFrame, display: true)
                activePanel.orderFrontRegardless()
                isVisible = true
            } else {
                activePanel.alphaValue = 0
                activePanel.setFrame(startFrame, display: true)
                activePanel.orderFrontRegardless()
                isVisible = true

                NSAnimationContext.runAnimationGroup { ctx in
                    ctx.duration = 0.18
                    ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                    activePanel.animator().alphaValue = 1
                    activePanel.animator().setFrame(endFrame, display: true)
                }
            }
        } else {
            activePanel.setFrame(endFrame, display: true)
            activePanel.orderFrontRegardless()
        }

        startActiveTimersAndMonitors()
        Task {
            await store.refreshSnapshots()
            self.repositionIfVisible()
        }
    }

    public func hide() {
        guard isVisible, let activePanel = panel else { return }
        isVisible = false
        stopActiveTimersAndMonitors()

        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            activePanel.alphaValue = 0
            tearDownPanelContent()
            return
        }

        NSAnimationContext.runAnimationGroup(
            { ctx in
                ctx.duration = 0.14
                ctx.timingFunction = CAMediaTimingFunction(name: .easeIn)
                activePanel.animator().alphaValue = 0
            },
            completionHandler: { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self, !self.isVisible else { return }
                    self.tearDownPanelContent()
                }
            }
        )
    }

    public func repositionIfVisible() {
        guard isVisible, let activePanel = panel, let hostingView else { return }
        hostingView.layoutSubtreeIfNeeded()
        let fitted = hostingView.fittingSize
        let height = min(max(fitted.height, 210), 600)
        let size = NSSize(width: 392, height: height)
        let screen = screenForAnchor(lastAnchorFrame)
        let origin = Self.computePanelOrigin(
            panelSize: size,
            placement: store.config.placement,
            offsetX: store.config.offsetX,
            offsetY: store.config.offsetY,
            screen: screen,
            anchorFrame: lastAnchorFrame
        )
        activePanel.setFrame(NSRect(origin: origin, size: size), display: true)
    }

    public func showStartupSplash() {
        guard splashPanel == nil else { return }

        let screen = NSScreen.main ?? NSScreen.screens.first
        let splashSize = NSSize(width: 312, height: 196)
        let origin: NSPoint
        if let screen {
            let visible = screen.visibleFrame
            let x = round(visible.midX - splashSize.width / 2)
            let y = round(visible.midY - splashSize.height / 2)
            origin = NSPoint(x: x, y: y)
        } else {
            origin = NSPoint(x: 400, y: 400)
        }

        let sp = SkivePanel(
            contentRect: NSRect(origin: origin, size: splashSize),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        sp.isFloatingPanel = true
        sp.level = .statusBar
        sp.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        sp.isOpaque = false
        sp.backgroundColor = .clear
        sp.hasShadow = false
        sp.hidesOnDeactivate = false
        sp.ignoresMouseEvents = false

        let host = NSHostingView(
            rootView: SplashView(theme: store.config.theme) { [weak self] in
                Task { @MainActor [weak self] in
                    self?.dismissStartupSplash()
                }
            }
        )
        host.frame = NSRect(origin: .zero, size: splashSize)
        sp.contentView = host
        sp.alphaValue = 0
        sp.orderFrontRegardless()
        splashPanel = sp

        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            sp.alphaValue = 1
        } else {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.22
                ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                sp.animator().alphaValue = 1
            }
        }

        // 1.15s Liquid Glass splash card before clean teardown
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.15) { [weak self] in
            Task { @MainActor [weak self] in
                self?.dismissStartupSplash()
            }
        }
    }

    private func dismissStartupSplash() {
        guard let sp = splashPanel else { return }
        NSAnimationContext.runAnimationGroup(
            { ctx in
                ctx.duration = 0.22
                ctx.timingFunction = CAMediaTimingFunction(name: .easeIn)
                sp.animator().alphaValue = 0
            },
            completionHandler: { [weak self] in
                Task { @MainActor [weak self] in
                    self?.splashPanel?.contentView = nil
                    self?.splashPanel?.orderOut(nil)
                    self?.splashPanel = nil
                }
            }
        )
    }

    private func ensurePanelAndContent() -> SkivePanel {
        if let existing = panel, hostingView != nil {
            return existing
        }

        let createdPanel = panel ?? SkivePanel(
            contentRect: NSRect(x: 0, y: 0, width: 392, height: 420),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        createdPanel.isFloatingPanel = true
        createdPanel.level = .statusBar
        createdPanel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        createdPanel.isOpaque = false
        createdPanel.backgroundColor = .clear
        createdPanel.hasShadow = false
        createdPanel.hidesOnDeactivate = false

        let clock = PanelClockModel()
        let rootView = FloatingPanelRootView(
            store: store,
            clock: clock,
            onClose: { [weak self] in self?.hide() },
            onQuit: onQuit
        )
        let host = NSHostingView(rootView: rootView)
        createdPanel.contentView = host

        self.panel = createdPanel
        self.clockModel = clock
        self.hostingView = host

        configCancellable = store.objectWillChange.sink { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.repositionIfVisible()
            }
        }

        return createdPanel
    }

    private func tearDownPanelContent() {
        panel?.orderOut(nil)
        panel?.contentView = nil
        hostingView = nil
        clockModel = nil
        configCancellable?.cancel()
        configCancellable = nil
    }

    private func startActiveTimersAndMonitors() {
        stopActiveTimersAndMonitors()

        // Active-only timer for live countdowns; invalidated immediately on hide -> 0.0% idle CPU.
        uiRefreshTimer = Timer.scheduledTimer(withTimeInterval: 30.0, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.clockModel?.now = Date()
            }
        }

        globalClickMonitor = NSEvent.addGlobalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown]
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.isVisible else { return }
                let screenPoint = NSEvent.mouseLocation
                if let frame = self.panel?.frame, frame.contains(screenPoint) {
                    return
                }
                if let anchor = self.lastAnchorFrame, anchor.contains(screenPoint) {
                    return
                }
                self.hide()
            }
        }

        localKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            if event.keyCode == 53 { // Escape
                Task { @MainActor [weak self] in
                    self?.hide()
                }
                return nil
            }
            return event
        }
    }

    private func stopActiveTimersAndMonitors() {
        uiRefreshTimer?.invalidate()
        uiRefreshTimer = nil

        if let globalClickMonitor {
            NSEvent.removeMonitor(globalClickMonitor)
            self.globalClickMonitor = nil
        }
        if let localKeyMonitor {
            NSEvent.removeMonitor(localKeyMonitor)
            self.localKeyMonitor = nil
        }
    }

    private func screenForAnchor(_ anchorFrame: NSRect?) -> NSScreen? {
        if let anchorFrame {
            let center = NSPoint(x: anchorFrame.midX, y: anchorFrame.midY)
            if let hit = NSScreen.screens.first(where: { $0.frame.contains(center) }) {
                return hit
            }
        }
        let mouse = NSEvent.mouseLocation
        return NSScreen.screens.first(where: { $0.frame.contains(mouse) })
            ?? NSScreen.main
            ?? NSScreen.screens.first
    }

    private func isFrontScreenInFullscreen(anchorFrame: NSRect?) -> Bool {
        guard let screen = screenForAnchor(anchorFrame) else { return false }
        // In macOS native fullscreen, the menu bar hides unless hovered so visibleFrame matches frame height
        // (ignoring Dock on edge) or safeAreaInsets.top disappears when hidden.
        let topBarHidden = abs(screen.frame.maxY - screen.visibleFrame.maxY) < 2.0
        return topBarHidden && screen.safeAreaInsets.top == 0
    }

    public static func computePanelOrigin(
        panelSize: NSSize,
        placement: NotchPlacement,
        offsetX: Int,
        offsetY: Int,
        screen: NSScreen?,
        anchorFrame: NSRect?
    ) -> NSPoint {
        guard let screen else {
            return NSPoint(x: 200 + CGFloat(offsetX), y: 400 - CGFloat(offsetY))
        }

        let visible = screen.visibleFrame
        let full = screen.frame
        let hasNotch = screen.safeAreaInsets.top > 0
        let dx = CGFloat(offsetX)
        let dy = CGFloat(offsetY)

        var x: CGFloat
        var y: CGFloat

        switch placement {
        case .notchTopCenter:
            x = full.midX - panelSize.width / 2
            let gap: CGFloat = hasNotch ? 6 : 10
            y = visible.maxY - panelSize.height - gap

        case .belowBarCenter:
            x = full.midX - panelSize.width / 2
            y = visible.maxY - panelSize.height - 14

        case .topRight:
            if let anchorFrame {
                x = anchorFrame.midX - panelSize.width / 2
            } else {
                x = visible.maxX - panelSize.width - 12
            }
            y = visible.maxY - panelSize.height - 8

        case .topLeft:
            x = visible.minX + 12
            y = visible.maxY - panelSize.height - 8
        }

        x += dx
        y -= dy

        let minX = visible.minX + 8
        let maxX = max(minX, visible.maxX - panelSize.width - 8)
        let minY = visible.minY + 8
        let maxY = max(minY, visible.maxY - panelSize.height - 4)

        x = min(max(x, minX), maxX)
        y = min(max(y, minY), maxY)
        return NSPoint(x: round(x), y: round(y))
    }
}
