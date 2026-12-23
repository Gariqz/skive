import AppKit
import SwiftUI

public struct SplashView: View {
    public let theme: ThemeMode
    public let onDismiss: () -> Void

    @Environment(\.colorScheme) private var systemColorScheme
    @State private var appeared = false
    @State private var progress: CGFloat = 0.18

    public init(theme: ThemeMode = .dark, onDismiss: @escaping () -> Void = {}) {
        self.theme = theme
        self.onDismiss = onDismiss
    }

    public var body: some View {
        let palette = GlassPalette.resolve(theme: theme, systemColorScheme: systemColorScheme)
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

        LiquidGlassPanelContainer(theme: theme, cornerRadius: 24) {
            VStack(spacing: 12) {
                SkiveSquircleIcon(size: 62)
                    .scaleEffect(appeared || reduceMotion ? 1.0 : 0.88)

                VStack(spacing: 3) {
                    Text("Skive")
                        .font(.system(size: 22, weight: .semibold, design: .default))
                        .foregroundStyle(palette.textPrimary)

                    Text("AI Quota Monitor")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
                }

                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(palette.trackBackground)
                            .frame(height: 4.5)

                        Capsule()
                            .fill(palette.accent)
                            .frame(
                                width: max(12, geo.size.width * (reduceMotion ? 1.0 : progress)),
                                height: 4.5
                            )
                    }
                }
                .frame(width: 176, height: 5)
                .padding(.top, 4)
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 20)
            .opacity(appeared || reduceMotion ? 1.0 : 0.0)
        }
        .frame(width: 312, height: 196)
        .contentShape(Rectangle())
        .onTapGesture {
            onDismiss()
        }
        .onAppear {
            if reduceMotion {
                appeared = true
                progress = 1.0
            } else {
                withAnimation(.easeOut(duration: 0.25)) {
                    appeared = true
                }
                withAnimation(.easeInOut(duration: 0.95)) {
                    progress = 1.0
                }
            }
        }
    }
}
