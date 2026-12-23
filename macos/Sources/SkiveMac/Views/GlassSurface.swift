import AppKit
import SwiftUI

public struct GlassPalette: Sendable {
    public let isDark: Bool
    public let shellTop: Color
    public let shellBottom: Color
    public let cardTop: Color
    public let cardBottom: Color
    public let cardElevatedTint: Color
    public let textPrimary: Color
    public let textSecondary: Color
    public let textMuted: Color
    public let rimTop: Color
    public let rimMid: Color
    public let rimBottom: Color
    public let cardRimTop: Color
    public let cardRimMid: Color
    public let cardRimBottom: Color
    public let trackBackground: Color
    public let accent: Color
    public let systemBlue: Color
    public let healthy: Color
    public let connected: Color
    public let caution: Color
    public let critical: Color
    public let divider: Color

    public static func resolve(theme: ThemeMode, systemColorScheme: ColorScheme) -> GlassPalette {
        let dark: Bool
        switch theme {
        case .dark:
            dark = true
        case .light:
            dark = false
        case .system:
            dark = (systemColorScheme == .dark)
        }

        if dark {
            return GlassPalette(
                isDark: true,
                shellTop: Color(red: 0x26 / 255.0, green: 0x2B / 255.0, blue: 0x36 / 255.0).opacity(0.80),
                shellBottom: Color(red: 0x14 / 255.0, green: 0x18 / 255.0, blue: 0x22 / 255.0).opacity(0.86),
                cardTop: Color.white.opacity(0.085),
                cardBottom: Color.white.opacity(0.042),
                cardElevatedTint: Color.white.opacity(0.11),
                textPrimary: Color(red: 0xF5 / 255.0, green: 0xF5 / 255.0, blue: 0xF7 / 255.0),
                textSecondary: Color(red: 0xA6 / 255.0, green: 0xAC / 255.0, blue: 0xB8 / 255.0),
                textMuted: Color(red: 0x7D / 255.0, green: 0x84 / 255.0, blue: 0x94 / 255.0),
                rimTop: Color.white.opacity(0.28),
                rimMid: Color.white.opacity(0.09),
                rimBottom: Color.white.opacity(0.16),
                cardRimTop: Color.white.opacity(0.21),
                cardRimMid: Color.white.opacity(0.06),
                cardRimBottom: Color.white.opacity(0.11),
                trackBackground: Color.white.opacity(0.11),
                accent: Color(red: 0x2A / 255.0, green: 0xC4 / 255.0, blue: 0xD6 / 255.0),
                systemBlue: Color(red: 0x0A / 255.0, green: 0x84 / 255.0, blue: 0xFF / 255.0),
                healthy: Color(red: 0x2A / 255.0, green: 0xC4 / 255.0, blue: 0xD6 / 255.0),
                connected: Color(red: 0x30 / 255.0, green: 0xD1 / 255.0, blue: 0x58 / 255.0),
                caution: Color(red: 0xFF / 255.0, green: 0x9F / 255.0, blue: 0x0A / 255.0),
                critical: Color(red: 0xFF / 255.0, green: 0x45 / 255.0, blue: 0x3A / 255.0),
                divider: Color.white.opacity(0.09)
            )
        } else {
            return GlassPalette(
                isDark: false,
                shellTop: Color(red: 0xFC / 255.0, green: 0xFD / 255.0, blue: 0xFF / 255.0).opacity(0.82),
                shellBottom: Color(red: 0xEE / 255.0, green: 0xF1 / 255.0, blue: 0xF7 / 255.0).opacity(0.87),
                cardTop: Color.white.opacity(0.78),
                cardBottom: Color.white.opacity(0.64),
                cardElevatedTint: Color.white.opacity(0.86),
                textPrimary: Color(red: 0x1D / 255.0, green: 0x1D / 255.0, blue: 0x1F / 255.0),
                textSecondary: Color(red: 0x56 / 255.0, green: 0x5C / 255.0, blue: 0x68 / 255.0),
                textMuted: Color(red: 0x78 / 255.0, green: 0x7E / 255.0, blue: 0x8C / 255.0),
                rimTop: Color.white.opacity(0.92),
                rimMid: Color.black.opacity(0.10),
                rimBottom: Color.black.opacity(0.13),
                cardRimTop: Color.white.opacity(0.88),
                cardRimMid: Color.black.opacity(0.06),
                cardRimBottom: Color.black.opacity(0.09),
                trackBackground: Color.black.opacity(0.09),
                accent: Color(red: 0x00 / 255.0, green: 0xA8 / 255.0, blue: 0xBA / 255.0),
                systemBlue: Color(red: 0x00 / 255.0, green: 0x7A / 255.0, blue: 0xFF / 255.0),
                healthy: Color(red: 0x00 / 255.0, green: 0xA8 / 255.0, blue: 0xBA / 255.0),
                connected: Color(red: 0x28 / 255.0, green: 0xB4 / 255.0, blue: 0x4A / 255.0),
                caution: Color(red: 0xE6 / 255.0, green: 0x7E / 255.0, blue: 0x00 / 255.0),
                critical: Color(red: 0xE0 / 255.0, green: 0x31 / 255.0, blue: 0x26 / 255.0),
                divider: Color.black.opacity(0.08)
            )
        }
    }

    public var cardTint: Color { cardTop }

    public func color(for health: QuotaHealth) -> Color {
        switch health {
        case .healthy: return healthy
        case .caution: return caution
        case .critical: return critical
        }
    }
}

public struct VisualEffectBackdrop: NSViewRepresentable {
    public let material: NSVisualEffectView.Material
    public let blendingMode: NSVisualEffectView.BlendingMode
    public let appearanceName: NSAppearance.Name?

    public init(
        material: NSVisualEffectView.Material = .hudWindow,
        blendingMode: NSVisualEffectView.BlendingMode = .behindWindow,
        appearanceName: NSAppearance.Name? = nil
    ) {
        self.material = material
        self.blendingMode = blendingMode
        self.appearanceName = appearanceName
    }

    public func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = material
        view.blendingMode = blendingMode
        view.state = .active
        if let appearanceName {
            view.appearance = NSAppearance(named: appearanceName)
        }
        return view
    }

    public func updateNSView(_ nsView: NSVisualEffectView, context: Context) {
        nsView.material = material
        nsView.blendingMode = blendingMode
        nsView.state = .active
        nsView.appearance = appearanceName.flatMap { NSAppearance(named: $0) }
    }
}

public struct LiquidGlassPanelContainer<Content: View>: View {
    public let theme: ThemeMode
    public let cornerRadius: CGFloat
    private let content: Content

    @Environment(\.colorScheme) private var systemColorScheme

    public init(
        theme: ThemeMode,
        cornerRadius: CGFloat = 22,
        @ViewBuilder content: () -> Content
    ) {
        self.theme = theme
        self.cornerRadius = cornerRadius
        self.content = content()
    }

    public var body: some View {
        let palette = GlassPalette.resolve(theme: theme, systemColorScheme: systemColorScheme)
        let appearanceName: NSAppearance.Name? = {
            switch theme {
            case .dark: return .darkAqua
            case .light: return .aqua
            case .system: return nil
            }
        }()

        ZStack {
            VisualEffectBackdrop(
                material: .hudWindow,
                blendingMode: .behindWindow,
                appearanceName: appearanceName
            )

            LinearGradient(
                colors: [palette.shellTop, palette.shellBottom],
                startPoint: .top,
                endPoint: .bottom
            )

            // Subtle radial Apple Teal glass sheen
            RadialGradient(
                colors: [
                    palette.accent.opacity(palette.isDark ? 0.10 : 0.06),
                    Color.clear,
                ],
                center: .topLeading,
                startRadius: 8,
                endRadius: 280
            )

            content
        }
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .strokeBorder(
                    LinearGradient(
                        colors: [palette.rimTop, palette.rimMid, palette.rimBottom],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 1.0
                )
        )
        .shadow(
            color: Color.black.opacity(palette.isDark ? 0.44 : 0.16),
            radius: 22,
            x: 0,
            y: 12
        )
        .preferredColorScheme(preferredScheme)
    }

    private var preferredScheme: ColorScheme? {
        switch theme {
        case .dark: return .dark
        case .light: return .light
        case .system: return nil
        }
    }
}

public struct LiquidGlassCard<Content: View>: View {
    public let palette: GlassPalette
    public var cornerRadius: CGFloat = 18
    public var padding: CGFloat = 12
    private let content: Content

    public init(
        palette: GlassPalette,
        cornerRadius: CGFloat = 18,
        padding: CGFloat = 12,
        @ViewBuilder content: () -> Content
    ) {
        self.palette = palette
        self.cornerRadius = cornerRadius
        self.padding = padding
        self.content = content()
    }

    public var body: some View {
        content
            .padding(padding)
            .background(
                ZStack {
                    VisualEffectBackdrop(
                        material: .popover,
                        blendingMode: .withinWindow,
                        appearanceName: palette.isDark ? .darkAqua : .aqua
                    )
                    LinearGradient(
                        colors: [palette.cardTop, palette.cardBottom],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                }
            )
            .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(
                        LinearGradient(
                            colors: [palette.cardRimTop, palette.cardRimMid, palette.cardRimBottom],
                            startPoint: .top,
                            endPoint: .bottom
                        ),
                        lineWidth: 0.8
                    )
            )
    }
}

/// Vector Skive diagonal-bevel + 3 calibrated gauge ticks mark.
public struct SkiveBrandMark: View {
    public var size: CGFloat = 20
    public var accentColor: Color
    public var barColor: Color

    public init(size: CGFloat = 20, accentColor: Color, barColor: Color) {
        self.size = size
        self.accentColor = accentColor
        self.barColor = barColor
    }

    public var body: some View {
        Canvas { context, canvasSize in
            let s = min(canvasSize.width, canvasSize.height) / 64.0

            var bevel = Path()
            bevel.move(to: CGPoint(x: 9 * s, y: 24 * s))
            bevel.addLine(to: CGPoint(x: 55 * s, y: 12 * s))
            bevel.addLine(to: CGPoint(x: 55 * s, y: 19 * s))
            bevel.addLine(to: CGPoint(x: 9 * s, y: 31 * s))
            bevel.closeSubpath()
            context.fill(bevel, with: .color(accentColor))

            let tick1 = Path(
                roundedRect: CGRect(x: 13 * s, y: 35 * s, width: 8.5 * s, height: 19 * s),
                cornerRadius: 2.5 * s
            )
            context.fill(tick1, with: .color(barColor.opacity(0.92)))

            let tick2 = Path(
                roundedRect: CGRect(x: 27.75 * s, y: 31 * s, width: 8.5 * s, height: 23 * s),
                cornerRadius: 2.5 * s
            )
            context.fill(tick2, with: .color(accentColor))

            let tick3 = Path(
                roundedRect: CGRect(x: 42.5 * s, y: 27 * s, width: 8.5 * s, height: 27 * s),
                cornerRadius: 2.5 * s
            )
            context.fill(tick3, with: .color(barColor.opacity(0.68)))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Squircle app icon for Skive SplashView.
public struct SkiveSquircleIcon: View {
    public var size: CGFloat = 62

    public init(size: CGFloat = 62) {
        self.size = size
    }

    public var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [
                            Color(red: 0x1E / 255.0, green: 0x2B / 255.0, blue: 0x3A / 255.0),
                            Color(red: 0x11 / 255.0, green: 0x18 / 255.0, blue: 0x24 / 255.0),
                            Color(red: 0x09 / 255.0, green: 0x0D / 255.0, blue: 0x14 / 255.0),
                        ],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                )
                .overlay(
                    RadialGradient(
                        colors: [
                            Color(red: 0x2A / 255.0, green: 0xC4 / 255.0, blue: 0xD6 / 255.0).opacity(0.36),
                            Color(red: 0x0A / 255.0, green: 0x84 / 255.0, blue: 0xFF / 255.0).opacity(0.14),
                            Color.clear,
                        ],
                        center: .topLeading,
                        startRadius: 2,
                        endRadius: size * 0.9
                    )
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.25, style: .continuous))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
                        .strokeBorder(
                            LinearGradient(
                                colors: [
                                    Color.white.opacity(0.46),
                                    Color.white.opacity(0.10),
                                    Color.white.opacity(0.22),
                                ],
                                startPoint: .top,
                                endPoint: .bottom
                            ),
                            lineWidth: 1.0
                        )
                )

            SkiveBrandMark(
                size: size * 0.68,
                accentColor: Color(red: 0x60 / 255.0, green: 0xEF / 255.0, blue: 0xFF / 255.0),
                barColor: Color(red: 0xF5 / 255.0, green: 0xF5 / 255.0, blue: 0xF7 / 255.0)
            )
        }
        .frame(width: size, height: size)
    }
}

public struct ProviderGlyph: View {
    public let provider: ProviderID
    public let palette: GlassPalette
    public var size: CGFloat = 26

    public init(provider: ProviderID, palette: GlassPalette, size: CGFloat = 26) {
        self.provider = provider
        self.palette = palette
        self.size = size
    }

    public var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                .fill(palette.cardElevatedTint)
                .overlay(
                    RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                        .strokeBorder(palette.cardRimTop.opacity(0.55), lineWidth: 0.6)
                )

            if let image = loadTemplateLogo(slug: provider.slug) {
                Image(nsImage: image)
                    .resizable()
                    .renderingMode(.template)
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .foregroundStyle(palette.textPrimary)
                    .frame(width: size * 0.62, height: size * 0.62)
            } else {
                Text(provider.shortCode)
                    .font(.system(size: size * 0.36, weight: .bold, design: .rounded))
                    .foregroundStyle(palette.textPrimary)
            }
        }
        .frame(width: size, height: size)
    }

    private func loadTemplateLogo(slug: String) -> NSImage? {
        let url =
            Bundle.main.url(forResource: slug, withExtension: "png", subdirectory: "logos")
            ?? Bundle.main.url(forResource: slug, withExtension: "png")
        guard let url, let image = NSImage(contentsOf: url) else {
            return nil
        }
        image.isTemplate = true
        return image
    }
}

public struct FreshnessBadge: View {
    public let freshness: FreshnessState
    public let palette: GlassPalette

    public init(freshness: FreshnessState, palette: GlassPalette) {
        self.freshness = freshness
        self.palette = palette
    }

    public var body: some View {
        let tint: Color = {
            switch freshness {
            case .current:
                return palette.connected
            case .stale, .rateLimited:
                return palette.caution
            case .authRequired, .unavailable:
                return palette.critical
            case .notConfigured:
                return palette.textMuted
            }
        }()

        HStack(spacing: 4) {
            Circle()
                .fill(tint)
                .frame(width: 5.5, height: 5.5)
            Text(freshness.badgeLabel)
                .font(.system(size: 10, weight: .semibold, design: .rounded))
                .foregroundStyle(tint)
        }
        .padding(.horizontal, 6.5)
        .padding(.vertical, 2.5)
        .background(tint.opacity(palette.isDark ? 0.14 : 0.12))
        .clipShape(Capsule())
    }
}
