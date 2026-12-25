import AnvilFFI
import SwiftUI

/// Compact proportional bar used for languages and prod/test/docs/config breakdowns.
struct ProportionalBarView: View {
    @Environment(\.anvilPalette) private var palette

    struct Segment: Identifiable {
        let id: String
        let label: String
        let pct: Double
        let slot: String
    }

    let segments: [Segment]

    var body: some View {
        let nonZero = segments.filter { $0.pct > 0 }
        let total = max(nonZero.reduce(0) { $0 + $1.pct }, 0.001)
        GeometryReader { geo in
            HStack(spacing: 1) {
                ForEach(nonZero) { seg in
                    Rectangle()
                        .fill(palette.color(forSlot: seg.slot))
                        .frame(width: max(2, geo.size.width * (seg.pct / total)))
                }
            }
        }
        .frame(height: 8)
        .clipShape(Capsule())
    }
}

/// Thin language bar shown on repo pages linking to Stats (`dist/@/views/stats.js` `strip()`).
public struct LanguageStripView: View {
    @Environment(\.anvilPalette) private var palette
    let report: FfiStatsReport
    let onTap: () -> Void

    public init(report: FfiStatsReport, onTap: @escaping () -> Void) {
        self.report = report
        self.onTap = onTap
    }

    public var body: some View {
        let langs = report.stats.languages
        if !langs.isEmpty {
            let slots = AnvilFormatter.languageSlots(langs.map(\.language))
            let segments = zip(langs, slots).map { lang, slot in
                ProportionalBarView.Segment(id: lang.language, label: lang.language, pct: lang.locPct, slot: slot)
            }
            let testPct = AnvilFormatter.testCodePercent(report.stats.loc)

            Button(action: onTap) {
                VStack(alignment: .leading, spacing: 6) {
                    ProportionalBarView(segments: segments)
                    HStack(spacing: 10) {
                        ForEach(Array(zip(langs.prefix(3), slots.prefix(3))), id: \.0.language) { lang, slot in
                            HStack(spacing: 4) {
                                Circle().fill(palette.color(forSlot: slot)).frame(width: 7, height: 7)
                                Text("\(lang.language) \(AnvilFormatter.percent(lang.locPct))")
                                    .anvilMono(11)
                                    .foregroundStyle(palette.fg)
                            }
                        }
                        Spacer()
                        if let testPct {
                            StatePill("prod \(AnvilFormatter.percent(100 - testPct)) / test \(AnvilFormatter.percent(testPct))", tone: .quiet)
                        }
                    }
                }
                .anvilCard(palette)
            }
            .buttonStyle(.plain)
        }
    }
}

/// Full repo code stats view matching `dist/@/views/stats.js`.
public struct StatsView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let gitRef: String?
    let onNavigate: (RepoRoute) -> Void

    @State private var report: FfiStatsReport?
    @State private var isLoading = false
    @State private var errorMessage: String?

    public init(
        store: AnvilAppStore,
        repo: String,
        gitRef: String? = nil,
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.gitRef = gitRef
        self.onNavigate = onNavigate
    }

    private var activeRef: String? {
        gitRef ?? store.repoInfo(named: repo)?.defaultBranch
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if !store.capabilities.supportsStats {
                    AnvilEmptyState("stats not available on this server")
                } else if isLoading && report == nil {
                    AnvilLoadingView("loading stats…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if let report {
                    let s = report.stats
                    HStack(spacing: 8) {
                        BranchPickerMenu(
                            currentRef: report.gitRef,
                            branches: store.repoInfo(named: repo)?.branches ?? [report.gitRef]
                        ) { newRef in
                            onNavigate(.stats(repo: repo, gitRef: newRef))
                        }
                        Text(AnvilFormatter.shortSha(s.commit))
                            .anvilMono(12)
                            .foregroundStyle(palette.cyan)
                        Spacer()
                        if store.capabilities.supportsBrowse {
                            Button("Code") {
                                onNavigate(.tree(repo: repo, refAndPath: report.gitRef))
                            }
                            .anvilMono(12, weight: .semibold)
                            .buttonStyle(.soft)
                        }
                    }

                    languagesSection(s.languages)
                    linesSection(s.loc)
                    qualitySection(report)
                    fileMetricSection(
                        title: "largest files",
                        ref: report.gitRef,
                        rows: s.largestFiles.map { file in
                            (
                                path: file.path,
                                sub: "\(file.language.isEmpty ? "—" : file.language) · prod \(AnvilFormatter.count(file.prodLoc)) · test \(AnvilFormatter.count(file.testLoc))",
                                trailing: "\(AnvilFormatter.count(file.loc)) loc"
                            )
                        }
                    )
                    fileMetricSection(
                        title: "hotspots · 14d",
                        ref: report.gitRef,
                        rows: s.hotspots14d.map { spot in
                            (
                                path: spot.path,
                                sub: AnvilFormatter.ago(spot.lastCommitTime),
                                trailing: AnvilFormatter.plural(spot.commits, "commit")
                            )
                        }
                    )
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(activeRef ?? ""):\(store.capabilities.supportsStats)",
                  load: load, refresh: refresh)
    }

    private func refresh() async {
        if errorMessage == nil, let report, await !store.statsChanged(repo: repo, report: report) { return }
        await load()
    }

    @ViewBuilder
    private func languagesSection(_ langs: [FfiLanguageStat]) -> some View {
        sectionTitle("languages")
        if langs.isEmpty {
            AnvilEmptyState("no source files")
        } else {
            let slots = AnvilFormatter.languageSlots(langs.map(\.language))
            VStack(alignment: .leading, spacing: 10) {
                ProportionalBarView(
                    segments: zip(langs, slots).map { l, slot in
                        ProportionalBarView.Segment(id: l.language, label: l.language, pct: l.locPct, slot: slot)
                    }
                )
                ForEach(Array(zip(langs, slots)), id: \.0.language) { lang, slot in
                    HStack {
                        Circle().fill(palette.color(forSlot: slot)).frame(width: 8, height: 8)
                        Text(lang.language)
                            .anvilMono(12, weight: .semibold)
                            .foregroundStyle(palette.fg)
                        Spacer()
                        Text(AnvilFormatter.percent(lang.locPct))
                            .anvilMono(12)
                            .foregroundStyle(palette.mute)
                        Text("\(AnvilFormatter.count(lang.loc)) loc")
                            .anvilMono(12)
                            .foregroundStyle(palette.fg)
                            .frame(minWidth: 74, alignment: .trailing)
                        Text("\(AnvilFormatter.count(lang.files))f")
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                            .frame(minWidth: 36, alignment: .trailing)
                    }
                }
            }
            .anvilCard(palette)
        }
    }

    @ViewBuilder
    private func linesSection(_ loc: FfiLocSummary) -> some View {
        let sum = max(Double(loc.prodLoc + loc.testLoc + loc.docsLoc + loc.configLoc), 1)
        let parts: [(name: String, loc: UInt64, slot: String)] = [
            ("prod", loc.prodLoc, "link"),
            ("test", loc.testLoc, "g"),
            ("docs", loc.docsLoc, "p"),
            ("config", loc.configLoc, "a"),
        ]
        sectionTitle("lines · \(AnvilFormatter.count(loc.totalLoc))")
        VStack(alignment: .leading, spacing: 8) {
            ProportionalBarView(
                segments: parts.map { p in
                    ProportionalBarView.Segment(id: p.name, label: p.name, pct: (Double(p.loc) / sum) * 100.0, slot: p.slot)
                }
            )
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), spacing: 8)], alignment: .leading, spacing: 6) {
                ForEach(parts, id: \.name) { p in
                    HStack(spacing: 4) {
                        Circle().fill(palette.color(forSlot: p.slot)).frame(width: 7, height: 7)
                        Text("\(p.name) \(AnvilFormatter.count(p.loc))")
                            .anvilMono(11)
                            .foregroundStyle(palette.fg)
                    }
                }
            }
            if let testPct = AnvilFormatter.testCodePercent(loc) {
                StatePill("test \(AnvilFormatter.percent(testPct)) of code", tone: .quiet)
            }
        }
        .anvilCard(palette)
    }

    @ViewBuilder
    private func qualitySection(_ report: FfiStatsReport) -> some View {
        sectionTitle("quality")
        let gk = report.stats.gatekeeper
        let checks = report.checks
        let checksText: (String, Color) = {
            if checks.total == 0 { return ("none", palette.mute) }
            if checks.failed > 0 { return ("failing \(checks.failed)/\(checks.total)", palette.red) }
            if checks.pending > 0 { return ("pending \(checks.pending)/\(checks.total)", palette.checking) }
            return ("passing \(checks.passed)/\(checks.total)", palette.green)
        }()

        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 10)], spacing: 10) {
            metricCard(title: "checks \(AnvilFormatter.shortSha(report.stats.commit))", value: checksText.0, color: checksText.1)
            ForEach(gk.ratchets, id: \.name) { ratchet in
                let val = ratchet.ceiling.map { String(format: "%.2f", $0) } ?? "—"
                metricCard(title: ratchet.name, value: val, color: palette.fg)
            }
            ForEach(gk.baselines, id: \.name) { baseline in
                metricCard(title: baseline.name, value: AnvilFormatter.count(baseline.count), color: palette.fg)
            }
        }
    }

    private func metricCard(title: String, value: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 11))
                .foregroundStyle(palette.mute)
                .lineLimit(1)
            Text(value)
                .anvilMono(14, weight: .bold)
                .foregroundStyle(color)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .anvilCard(palette)
    }

    @ViewBuilder
    private func fileMetricSection(
        title: String,
        ref: String,
        rows: [(path: String, sub: String, trailing: String)]
    ) -> some View {
        sectionTitle(title)
        if rows.isEmpty {
            AnvilEmptyState("none")
        } else {
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.offset) { idx, row in
                    let inner = HStack(alignment: .center, spacing: 8) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(row.path)
                                .anvilMono(12, weight: .medium)
                                .foregroundStyle(palette.fg)
                                .lineLimit(1)
                            if !row.sub.isEmpty {
                                Text(row.sub)
                                    .anvilMono(11)
                                    .foregroundStyle(palette.mute)
                            }
                        }
                        Spacer()
                        Text(row.trailing)
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                    }
                    .padding(.vertical, 8)
                    .contentShape(Rectangle())

                    if store.capabilities.supportsBrowse {
                        Button {
                            onNavigate(.blob(repo: repo, refAndPath: "\(ref)/\(row.path)", highlightLine: nil))
                        } label: {
                            inner
                        }
                        .buttonStyle(.plain)
                    } else {
                        inner
                    }

                    if idx < rows.count - 1 {
                        Divider().overlay(palette.line)
                    }
                }
            }
            .anvilCard(palette)
        }
    }

    private func sectionTitle(_ title: String) -> some View {
        Text(title.uppercased())
            .anvilMono(11, weight: .bold)
            .foregroundStyle(palette.mute)
    }

    private func load() async {
        guard store.capabilities.supportsStats else { return }
        let ref = activeRef
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            let loaded = try await store.getStats(repo: repo, gitRef: ref)
            guard ref == activeRef else { return }
            report = loaded
        } catch {
            guard ref == activeRef else { return }
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
