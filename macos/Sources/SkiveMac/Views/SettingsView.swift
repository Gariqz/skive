import SwiftUI

public struct SettingsView: View {
    @ObservedObject public var store: SkiveStore
    public let onBack: () -> Void

    @Environment(\.colorScheme) private var systemColorScheme
    @State private var nineRouterDraft: String = ""

    public init(store: SkiveStore, onBack: @escaping () -> Void) {
        self.store = store
        self.onBack = onBack
    }

    public var body: some View {
        let palette = GlassPalette.resolve(
            theme: store.config.theme,
            systemColorScheme: systemColorScheme
        )

        VStack(spacing: 10) {
            headerBar(palette: palette)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(spacing: 10) {
                    appearanceSection(palette: palette)
                    behaviorSection(palette: palette)
                    accountsSection(palette: palette)
                    providersSection(palette: palette)
                    doctorSection(palette: palette)
                }
                .padding(.vertical, 2)
            }
            .frame(maxHeight: 455)
        }
        .padding(14)
        .onAppear {
            nineRouterDraft = store.config.nineRouterUrl
        }
        .onChange(of: store.config.nineRouterUrl) { updated in
            nineRouterDraft = updated
        }
    }

    private func headerBar(palette: GlassPalette) -> some View {
        HStack(spacing: 10) {
            Button {
                onBack()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "chevron.left")
                        .font(.system(size: 11, weight: .bold))
                    Text("Overview")
                        .font(.system(size: 11.5, weight: .semibold))
                }
                .foregroundStyle(palette.textPrimary)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(palette.cardTint)
                .clipShape(Capsule())
                .overlay(Capsule().strokeBorder(palette.divider, lineWidth: 0.7))
            }
            .buttonStyle(.plain)

            Spacer(minLength: 4)

            Text("Settings")
                .font(.system(size: 13.5, weight: .bold, design: .rounded))
                .foregroundStyle(palette.textPrimary)

            Spacer(minLength: 4)

            if store.isMutatingConfig {
                ProgressView()
                    .controlSize(.small)
                    .frame(width: 24)
            } else {
                Spacer()
                    .frame(width: 24)
            }
        }
    }

    private func appearanceSection(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 16, padding: 12) {
            VStack(alignment: .leading, spacing: 10) {
                sectionTitle("Appearance & Anchor", palette: palette)

                segmentedRow(
                    title: "Theme",
                    items: ThemeMode.allCases,
                    selection: store.config.theme,
                    label: { $0.label },
                    palette: palette,
                    onSelect: { theme in
                        Task { await store.setTheme(theme) }
                    }
                )

                segmentedRow(
                    title: "Display numbers",
                    items: NumberMode.allCases,
                    selection: store.config.numberMode,
                    label: { $0.label },
                    palette: palette,
                    onSelect: { mode in
                        Task { await store.setNumberMode(mode) }
                    }
                )

                VStack(alignment: .leading, spacing: 5) {
                    Text("Panel placement")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(palette.textSecondary)

                    HStack(spacing: 4) {
                        ForEach(NotchPlacement.allCases, id: \.self) { place in
                            let selected = (store.config.placement == place)
                            Button {
                                Task { await store.setPlacement(place) }
                            } label: {
                                Text(place.label)
                                    .font(.system(size: 10, weight: .semibold, design: .rounded))
                                    .foregroundStyle(selected ? palette.textPrimary : palette.textMuted)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 5)
                                    .background(selected ? palette.cardElevatedTint : Color.clear)
                                    .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(2)
                    .background(palette.trackBackground)
                    .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
                }
            }
        }
    }

    private func behaviorSection(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 16, padding: 12) {
            VStack(alignment: .leading, spacing: 9) {
                sectionTitle("Behavior & Refresh", palette: palette)

                let intervals = [1, 5, 15, 30, 60]
                segmentedRow(
                    title: "Refresh cadence",
                    items: intervals,
                    selection: store.config.refreshMinutes,
                    label: { "\($0)m" },
                    palette: palette,
                    onSelect: { mins in
                        Task { await store.setRefreshMinutes(mins) }
                    }
                )

                toggleRow(
                    title: "Hover menu item to expand",
                    isOn: store.config.hoverToExpand,
                    palette: palette,
                    onToggle: { val in
                        Task { await store.setHoverToExpand(val) }
                    }
                )

                toggleRow(
                    title: "Hide in fullscreen apps",
                    isOn: store.config.hideInFullscreen,
                    palette: palette,
                    onToggle: { val in
                        Task { await store.setHideInFullscreen(val) }
                    }
                )

                toggleRow(
                    title: "Launch at login",
                    isOn: store.config.launchAtLogin,
                    palette: palette,
                    onToggle: { val in
                        Task { await store.setLaunchAtLogin(val) }
                    }
                )

                VStack(alignment: .leading, spacing: 4) {
                    Text("9Router local endpoint")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(palette.textSecondary)

                    HStack(spacing: 6) {
                        TextField("http://127.0.0.1:20128", text: $nineRouterDraft)
                            .textFieldStyle(.plain)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textPrimary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(palette.trackBackground)
                            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))

                        Button("Apply") {
                            Task { await store.setNineRouterURL(nineRouterDraft) }
                        }
                        .buttonStyle(.plain)
                        .font(.system(size: 10.5, weight: .semibold))
                        .foregroundStyle(palette.textPrimary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(palette.accent.opacity(0.24))
                        .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                }
            }
        }
    }

    private func accountsSection(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 16, padding: 12) {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    sectionTitle("Accounts", palette: palette)
                    Spacer()
                    Button {
                        Task { await store.signInWithGoogleAntigravity() }
                    } label: {
                        Text(store.isAuthenticating ? "Signing in..." : "Sign in with Google")
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundStyle(palette.textPrimary)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 4)
                            .background(palette.accent.opacity(0.24))
                            .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .disabled(store.isAuthenticating)
                }

                if let msg = store.authStatusMessage, !msg.isEmpty {
                    Text(msg)
                        .font(.system(size: 10))
                        .foregroundStyle(palette.textSecondary)
                }

                if store.authAccounts.isEmpty {
                    Text("No stored Google OAuth accounts for Antigravity.")
                        .font(.system(size: 10))
                        .foregroundStyle(palette.textMuted)
                } else {
                    VStack(spacing: 6) {
                        ForEach(store.authAccounts) { acc in
                            HStack(spacing: 8) {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(acc.label)
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(palette.textPrimary)
                                    Text([acc.emailDisplay, acc.planName].compactMap { $0 }.joined(separator: " · "))
                                        .font(.system(size: 9.5))
                                        .foregroundStyle(palette.textMuted)
                                        .lineLimit(1)
                                }
                                Spacer(minLength: 4)
                                Button("Remove") {
                                    Task { await store.removeAccount(id: acc.id) }
                                }
                                .buttonStyle(.plain)
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(palette.critical)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(palette.critical.opacity(0.14))
                                .clipShape(Capsule())
                            }
                        }
                    }
                }
            }
        }
    }

    private func providersSection(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 16, padding: 12) {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    sectionTitle("Providers (15)", palette: palette)
                    Spacer()
                    Text("Track   Notch")
                        .font(.system(size: 9.5, weight: .semibold, design: .rounded))
                        .foregroundStyle(palette.textMuted)
                }

                VStack(spacing: 6) {
                    ForEach(store.providers) { provider in
                        ProviderPreferenceRow(
                            descriptor: provider,
                            palette: palette,
                            onToggleEnabled: { next in
                                Task {
                                    await store.toggleProvider(
                                        slug: provider.slug,
                                        field: .enabled,
                                        value: next
                                    )
                                }
                            },
                            onToggleNotch: { next in
                                Task {
                                    await store.toggleProvider(
                                        slug: provider.slug,
                                        field: .notch,
                                        value: next
                                    )
                                }
                            }
                        )
                    }
                }
            }
        }
    }

    private func doctorSection(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 16, padding: 12) {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    sectionTitle("Diagnostics", palette: palette)
                    Spacer()
                    Button("Run Doctor") {
                        Task { await store.runDoctor() }
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(palette.accent.opacity(0.22))
                    .clipShape(Capsule())
                }

                if let doc = store.doctorReport {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("CLI v\(doc.version) · \(doc.os)/\(doc.arch)")
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundStyle(palette.textPrimary)
                        Text("\(doc.detectedCount)/\(doc.providers.count) auth detected · \(doc.enabledCount) tracked")
                            .font(.system(size: 10))
                            .foregroundStyle(palette.textSecondary)
                        if let dir = doc.appDataDir {
                            Text(dir)
                                .font(.system(size: 9.5, design: .monospaced))
                                .foregroundStyle(palette.textMuted)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }
                } else {
                    Text(store.resolvedCLIPath ?? "skive-cli path will be resolved on check")
                        .font(.system(size: 9.5, design: .monospaced))
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
        }
    }

    private func sectionTitle(_ title: String, palette: GlassPalette) -> some View {
        Text(title)
            .font(.system(size: 11.5, weight: .bold, design: .rounded))
            .foregroundStyle(palette.textPrimary)
    }

    private func segmentedRow<T: Hashable>(
        title: String,
        items: [T],
        selection: T,
        label: @escaping (T) -> String,
        palette: GlassPalette,
        onSelect: @escaping (T) -> Void
    ) -> some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(palette.textSecondary)

            Spacer(minLength: 4)

            HStack(spacing: 2) {
                ForEach(items, id: \.self) { item in
                    let isSelected = (item == selection)
                    Button {
                        if item != selection {
                            onSelect(item)
                        }
                    } label: {
                        Text(label(item))
                            .font(.system(size: 10, weight: .semibold, design: .rounded))
                            .foregroundStyle(isSelected ? palette.textPrimary : palette.textMuted)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(isSelected ? palette.cardElevatedTint : Color.clear)
                            .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(2)
            .background(palette.trackBackground)
            .clipShape(Capsule())
        }
    }

    private func toggleRow(
        title: String,
        isOn: Bool,
        palette: GlassPalette,
        onToggle: @escaping (Bool) -> Void
    ) -> some View {
        HStack {
            Text(title)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(palette.textSecondary)

            Spacer()

            PillSwitch(isOn: isOn, tint: palette.systemBlue, palette: palette, onToggle: onToggle)
        }
    }
}

private struct ProviderPreferenceRow: View {
    let descriptor: ProviderDescriptor
    let palette: GlassPalette
    let onToggleEnabled: (Bool) -> Void
    let onToggleNotch: (Bool) -> Void

    var body: some View {
        HStack(spacing: 8) {
            ProviderGlyph(provider: descriptor.id, palette: palette, size: 22)

            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 5) {
                    Text(descriptor.displayName)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(palette.textPrimary)

                    Circle()
                        .fill(descriptor.authDetected ? palette.connected : palette.textMuted.opacity(0.45))
                        .frame(width: 5, height: 5)
                        .help(descriptor.authDetected ? "Credentials detected" : "No credentials detected")
                }

                Text(descriptor.subtitleHint)
                    .font(.system(size: 9.5))
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(1)
            }

            Spacer(minLength: 4)

            PillSwitch(
                isOn: descriptor.enabled,
                tint: palette.connected,
                palette: palette,
                onToggle: onToggleEnabled
            )
            .help("Track \(descriptor.displayName)")

            PillSwitch(
                isOn: descriptor.showInNotch,
                tint: palette.systemBlue,
                palette: palette,
                onToggle: onToggleNotch
            )
            .help("Pin \(descriptor.displayName) to menu bar")
        }
        .padding(.vertical, 2)
    }
}

private struct PillSwitch: View {
    let isOn: Bool
    let tint: Color
    let palette: GlassPalette
    let onToggle: (Bool) -> Void

    var body: some View {
        Button {
            onToggle(!isOn)
        } label: {
            ZStack(alignment: isOn ? .trailing : .leading) {
                Capsule()
                    .fill(isOn ? tint.opacity(0.75) : palette.trackBackground)
                    .frame(width: 30, height: 17)
                    .overlay(Capsule().strokeBorder(palette.divider, lineWidth: 0.5))

                Circle()
                    .fill(Color.white)
                    .frame(width: 13, height: 13)
                    .padding(2)
                    .shadow(color: Color.black.opacity(0.22), radius: 1, x: 0, y: 1)
            }
            .animation(.easeOut(duration: 0.14), value: isOn)
        }
        .buttonStyle(.plain)
    }
}
