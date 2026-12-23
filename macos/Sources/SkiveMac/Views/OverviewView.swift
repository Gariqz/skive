import SwiftUI

public struct OverviewView: View {
    @ObservedObject public var store: SkiveStore
    public let now: Date
    public let onClose: () -> Void
    public let onQuit: () -> Void

    @Environment(\.colorScheme) private var systemColorScheme

    public init(
        store: SkiveStore,
        now: Date,
        onClose: @escaping () -> Void,
        onQuit: @escaping () -> Void
    ) {
        self.store = store
        self.now = now
        self.onClose = onClose
        self.onQuit = onQuit
    }

    public var body: some View {
        let palette = GlassPalette.resolve(
            theme: store.config.theme,
            systemColorScheme: systemColorScheme
        )

        VStack(spacing: 10) {
            headerBar(palette: palette)

            if let error = store.lastError {
                errorBanner(message: error, palette: palette)
            }

            if let best = store.bestPool {
                bestPoolChip(best, palette: palette)
            }

            if store.snapshots.isEmpty {
                emptyState(palette: palette)
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: 8) {
                        ForEach(store.snapshots) { snap in
                            ProviderSnapshotCard(
                                snapshot: snap,
                                activeAccount: store.activeAccount(for: snap),
                                numberMode: store.config.numberMode,
                                sparklinePoints: store.sparklinePoints(for: snap.provider),
                                depletionEtaMins: store.depletionEtas[snap.provider],
                                now: now,
                                palette: palette,
                                onSelectAccount: { idx in
                                    store.selectAccount(provider: snap.provider, index: idx)
                                }
                            )
                        }
                    }
                    .padding(.vertical, 2)
                }
                .frame(maxHeight: 420)
            }

            footerBar(palette: palette)
        }
        .padding(14)
    }

    private func headerBar(palette: GlassPalette) -> some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                SkiveBrandMark(
                    size: 18,
                    accentColor: palette.accent,
                    barColor: palette.textPrimary
                )
                VStack(alignment: .leading, spacing: 1) {
                    Text("Skive")
                        .font(.system(size: 13.5, weight: .bold, design: .rounded))
                        .foregroundStyle(palette.textPrimary)
                    Text(SkiveFormatting.relativeAge(fetchedAt: store.lastGeneratedAt, now: now))
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(palette.textMuted)
                }
            }

            Spacer(minLength: 4)

            NumberModeSegmentedToggle(
                selection: store.config.numberMode,
                palette: palette,
                onSelect: { mode in
                    Task {
                        await store.setNumberMode(mode)
                    }
                }
            )

            Button {
                Task {
                    await store.refreshSnapshots()
                }
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(store.isRefreshing ? palette.accent : palette.textSecondary)
                    .rotationEffect(.degrees(store.isRefreshing ? 360 : 0))
                    .animation(
                        store.isRefreshing
                            ? .linear(duration: 0.9).repeatForever(autoreverses: false)
                            : .default,
                        value: store.isRefreshing
                    )
                    .frame(width: 26, height: 26)
                    .background(palette.cardTint)
                    .clipShape(Circle())
                    .overlay(Circle().strokeBorder(palette.divider, lineWidth: 0.7))
            }
            .buttonStyle(.plain)
            .help("Refresh all enabled providers")

            Button {
                store.activeTab = .settings
            } label: {
                Image(systemName: "gearshape")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(palette.textSecondary)
                    .frame(width: 26, height: 26)
                    .background(palette.cardTint)
                    .clipShape(Circle())
                    .overlay(Circle().strokeBorder(palette.divider, lineWidth: 0.7))
            }
            .buttonStyle(.plain)
            .help("Open Skive settings")
        }
    }

    private func errorBanner(message: String, palette: GlassPalette) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 11))
                .foregroundStyle(palette.caution)
            Text(message)
                .font(.system(size: 10.5, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(2)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(palette.caution.opacity(palette.isDark ? 0.16 : 0.14))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.caution.opacity(0.35), lineWidth: 0.7)
        )
    }

    private func bestPoolChip(_ best: BestPoolRecommendation, palette: GlassPalette) -> some View {
        HStack(spacing: 8) {
            Circle()
                .fill(palette.connected)
                .frame(width: 6, height: 6)

            Text("Best Pool Now")
                .font(.system(size: 10, weight: .semibold, design: .rounded))
                .foregroundStyle(palette.textMuted)

            Text(best.displayName)
                .font(.system(size: 10.5, weight: .bold))
                .foregroundStyle(palette.textPrimary)

            Spacer(minLength: 4)

            Text("\(Int(best.remainingPercent.rounded()))% · \(best.windowLabel)")
                .font(.system(size: 10, weight: .semibold))
                .monospacedDigit()
                .foregroundStyle(palette.accent)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(palette.cardTint)
        .clipShape(Capsule())
        .overlay(Capsule().strokeBorder(palette.divider, lineWidth: 0.7))
        .help(best.switchHint)
    }

    private func emptyState(palette: GlassPalette) -> some View {
        LiquidGlassCard(palette: palette, cornerRadius: 14, padding: 18) {
            VStack(spacing: 8) {
                Image(systemName: store.isRefreshing ? "sparkles" : "gauge.with.dots.needle.33percent")
                    .font(.system(size: 22))
                    .foregroundStyle(palette.accent)

                Text(store.isRefreshing ? "Checking enabled providers..." : "No active quota snapshots")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)

                Text("Enable providers in Settings or run `skive-cli doctor` to inspect discovered auth.")
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textSecondary)
                    .multilineTextAlignment(.center)

                HStack(spacing: 8) {
                    Button("Open Settings") {
                        store.activeTab = .settings
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(palette.accent.opacity(0.24))
                    .clipShape(Capsule())

                    Button("Refresh") {
                        Task { await store.refreshSnapshots() }
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(palette.textSecondary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(palette.cardElevatedTint)
                    .clipShape(Capsule())
                }
                .padding(.top, 4)
            }
            .frame(maxWidth: .infinity)
        }
    }

    private func footerBar(palette: GlassPalette) -> some View {
        HStack(spacing: 8) {
            let enabledCount = store.config.providers.filter(\.enabled).count
            Text("\(enabledCount)/15 tracked · Refresh every \(store.config.refreshMinutes)m")
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(palette.textMuted)

            Spacer(minLength: 4)

            Button("Hide") {
                onClose()
            }
            .buttonStyle(.plain)
            .font(.system(size: 10.5, weight: .medium))
            .foregroundStyle(palette.textSecondary)

            Text("·")
                .font(.system(size: 10))
                .foregroundStyle(palette.textMuted)

            Button("Quit") {
                onQuit()
            }
            .buttonStyle(.plain)
            .font(.system(size: 10.5, weight: .medium))
            .foregroundStyle(palette.textSecondary)
        }
        .padding(.top, 2)
    }
}

private struct NumberModeSegmentedToggle: View {
    let selection: NumberMode
    let palette: GlassPalette
    let onSelect: (NumberMode) -> Void

    var body: some View {
        HStack(spacing: 2) {
            ForEach(NumberMode.allCases, id: \.self) { mode in
                let isSelected = (selection == mode)
                Button {
                    if selection != mode {
                        onSelect(mode)
                    }
                } label: {
                    Text(mode.label)
                        .font(.system(size: 10.5, weight: .semibold, design: .rounded))
                        .foregroundStyle(isSelected ? Color.white : palette.textMuted)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(
                            isSelected
                                ? palette.systemBlue
                                : Color.clear
                        )
                        .clipShape(Capsule())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(2)
        .background(palette.cardTint)
        .clipShape(Capsule())
        .overlay(Capsule().strokeBorder(palette.divider, lineWidth: 0.7))
    }
}

private struct ProviderSnapshotCard: View {
    let snapshot: ProviderSnapshot
    let activeAccount: AccountSnapshot?
    let numberMode: NumberMode
    let sparklinePoints: [Double]
    let depletionEtaMins: Int?
    let now: Date
    let palette: GlassPalette
    let onSelectAccount: (Int) -> Void

    var body: some View {
        LiquidGlassCard(palette: palette, cornerRadius: 18, padding: 12) {
            VStack(alignment: .leading, spacing: 9) {
                HStack(spacing: 9) {
                    ProviderGlyph(provider: snapshot.provider, palette: palette, size: 26)

                    VStack(alignment: .leading, spacing: 1.5) {
                        HStack(spacing: 6) {
                            Text(snapshot.provider.displayName)
                                .font(.system(size: 12.5, weight: .semibold))
                                .foregroundStyle(palette.textPrimary)

                            if let plan = activeAccount?.planName, !plan.isEmpty {
                                Text(plan)
                                    .font(.system(size: 9.5, weight: .semibold, design: .rounded))
                                    .foregroundStyle(palette.textSecondary)
                                    .padding(.horizontal, 5.5)
                                    .padding(.vertical, 1.5)
                                    .background(palette.cardElevatedTint)
                                    .clipShape(Capsule())
                            }
                        }

                        if let acc = activeAccount, !acc.accountLabel.isEmpty,
                           acc.accountLabel != snapshot.provider.displayName
                        {
                            Text(acc.accountLabel)
                                .font(.system(size: 10, weight: .medium))
                                .foregroundStyle(palette.textMuted)
                                .lineLimit(1)
                        }
                    }

                    Spacer(minLength: 4)

                    if snapshot.accounts.count > 1 {
                        Menu {
                            ForEach(Array(snapshot.accounts.enumerated()), id: \.offset) { idx, acc in
                                Button(acc.accountLabel) {
                                    onSelectAccount(idx)
                                }
                            }
                        } label: {
                            HStack(spacing: 3) {
                                Text("\(snapshot.accounts.count) accts")
                                    .font(.system(size: 9.5, weight: .semibold))
                                Image(systemName: "chevron.down")
                                    .font(.system(size: 8, weight: .bold))
                            }
                            .foregroundStyle(palette.textSecondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2.5)
                            .background(palette.cardElevatedTint)
                            .clipShape(Capsule())
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }

                    if let acc = activeAccount {
                        FreshnessBadge(freshness: acc.freshness, palette: palette)
                    }
                }

                if let acc = activeAccount {
                    if acc.windows.isEmpty {
                        if let detail = acc.freshness.detailMessage {
                            Text(detail)
                                .font(.system(size: 11))
                                .foregroundStyle(palette.textSecondary)
                                .padding(.top, 1)
                        }
                    } else {
                        VStack(spacing: 8) {
                            ForEach(acc.windows) { win in
                                QuotaWindowRow(
                                    window: win,
                                    numberMode: numberMode,
                                    now: now,
                                    palette: palette
                                )
                            }
                        }
                    }

                    if !acc.windows.isEmpty, let detail = acc.freshness.detailMessage, acc.freshness.isAlert {
                        Text(detail)
                            .font(.system(size: 10))
                            .foregroundStyle(palette.caution)
                    }

                    if sparklinePoints.count >= 2 || depletionEtaMins != nil {
                        HStack(spacing: 8) {
                            if sparklinePoints.count >= 2 {
                                SparklineMiniBars(points: sparklinePoints, palette: palette)
                            }
                            Spacer(minLength: 4)
                            if let eta = depletionEtaMins {
                                Text("ETA ~\(SkiveFormatting.compactDuration(TimeInterval(eta * 60)))")
                                    .font(.system(size: 9.5, weight: .semibold))
                                    .monospacedDigit()
                                    .foregroundStyle(eta < 60 ? palette.caution : palette.textMuted)
                            }
                        }
                        .padding(.top, 1)
                    }
                }
            }
        }
    }
}

private struct QuotaWindowRow: View {
    let window: QuotaWindow
    let numberMode: NumberMode
    let now: Date
    let palette: GlassPalette

    var body: some View {
        let displayed = window.displayPercent(mode: numberMode)
        let fillFraction = min(max(displayed / 100.0, 0.0), 1.0)
        let fillColor = palette.color(for: window.health)
        let paceTick = window.paceTickFraction(mode: numberMode, now: now)
        let paceEta = window.paceExhaustionSeconds(now: now)
        let figureColor: Color = window.health == .healthy ? palette.textPrimary : fillColor

        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(window.label)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(palette.textSecondary)

                if let detail = window.extraDetail, !detail.isEmpty {
                    Text("· \(detail)")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                }

                Spacer(minLength: 4)

                HStack(alignment: .firstTextBaseline, spacing: 3) {
                    Text("\(Int(displayed.rounded()))%")
                        .font(.system(size: 12, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(figureColor)
                    Text(numberMode == .left ? "left" : "used")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
                }
            }

            GeometryReader { geo in
                let width = geo.size.width
                let barWidth = max(fillFraction > 0 ? 4 : 0, width * fillFraction)

                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(palette.trackBackground)
                        .frame(height: 4.5)

                    Capsule()
                        .fill(
                            LinearGradient(
                                colors: [fillColor.opacity(0.92), fillColor],
                                startPoint: .leading,
                                endPoint: .trailing
                            )
                        )
                        .frame(width: barWidth, height: 4.5)

                    if let paceTick {
                        let tickX = min(max(width * paceTick - 1, 0), max(0, width - 2))
                        RoundedRectangle(cornerRadius: 1)
                            .fill(palette.textPrimary.opacity(0.85))
                            .frame(width: 2, height: 9)
                            .offset(x: tickX)
                    }
                }
            }
            .frame(height: 9)

            HStack(spacing: 6) {
                Text(window.formattedResetLine(now: now))
                    .font(.system(size: 9.5, weight: .medium))
                    .foregroundStyle(palette.textMuted)

                Spacer(minLength: 4)

                if let paceEta {
                    Text("Pace: ~\(SkiveFormatting.compactDuration(paceEta)) left")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(palette.caution)
                }
            }
        }
    }
}

private struct SparklineMiniBars: View {
    let points: [Double]
    let palette: GlassPalette

    var body: some View {
        HStack(alignment: .bottom, spacing: 2) {
            ForEach(Array(points.enumerated()), id: \.offset) { idx, pct in
                let clamped = min(max(pct / 100.0, 0.08), 1.0)
                let isLast = idx == points.count - 1
                Capsule()
                    .fill(isLast ? palette.accent : palette.textMuted.opacity(0.45))
                    .frame(width: 3, height: CGFloat(10.0 * clamped))
            }
        }
        .frame(height: 11, alignment: .bottom)
        .accessibilityHidden(true)
    }
}
