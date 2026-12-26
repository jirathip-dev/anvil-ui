import AnvilFFI
import SwiftUI

/// Branches list matching `dist/@/views/branches.js` with staging -> main promote shortcut,
/// ahead/behind compare links, and protected marks via `isProtectedMergeBase`.
public struct BranchesView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let onNavigate: (RepoRoute) -> Void

    @State private var branches: [FfiBranch] = []
    @State private var isLoading = false
    @State private var errorMessage: String?

    public init(store: AnvilAppStore, repo: String, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.repo = repo
        self.onNavigate = onNavigate
    }

    private var sortedBranches: [FfiBranch] {
        branches.sorted { a, b in
            if a.default != b.default { return a.default }
            return a.timestamp > b.timestamp
        }
    }

    private func promoteShortcutBase(names: [String]) -> String? {
        guard names.contains("staging") else { return nil }
        if names.contains("main") { return "main" }
        if names.contains("master") { return "master" }
        return nil
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                if !store.capabilities.supportsBrowse {
                    if let info = store.repoInfo(named: repo) {
                        VStack(spacing: 0) {
                            ForEach(info.branches, id: \.self) { name in
                                HStack(spacing: 8) {
                                    Text(name)
                                        .anvilMono(13, weight: .bold)
                                        .foregroundStyle(palette.fg)
                                    if name == info.defaultBranch {
                                        StatePill("default")
                                    }
                                    if isProtectedMergeBase(branch: name) {
                                        Image(systemName: "shield.lefthalf.filled")
                                            .foregroundStyle(palette.mute)
                                            .accessibilityLabel("Protected")
                                            .help("Protected")
                                    }
                                    Spacer()
                                }
                                .padding(.vertical, 10)
                                if name != info.branches.last {
                                    Divider().overlay(palette.line)
                                }
                            }
                        }
                        .anvilRows()
                    } else {
                        AnvilEmptyState("no such repo")
                    }
                } else if isLoading && branches.isEmpty {
                    AnvilLoadingView("loading branches…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if sortedBranches.isEmpty {
                    AnvilEmptyState("no branches")
                } else {
                    let names = sortedBranches.map(\.name)
                    if let base = promoteShortcutBase(names: names) {
                        Button {
                            onNavigate(.compare(repo: repo, base: base, head: "staging", threeDot: true))
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: "arrow.up.right.circle")
                                    .foregroundStyle(palette.mute)
                                Text("\(base) ← staging")
                                    .anvilMono(13, weight: .bold)
                                    .foregroundStyle(palette.cyan)
                                Spacer()
                                Text("Compare & Promote")
                                    .font(.system(size: 12, weight: .semibold))
                                    .foregroundStyle(palette.link)
                            }
                            .anvilCard(palette)
                        }
                        .buttonStyle(.plain)
                    }

                    let defaultName = sortedBranches.first(where: \.default)?.name
                    VStack(spacing: 0) {
                        ForEach(sortedBranches, id: \.name) { branch in
                            HStack(alignment: .center, spacing: 10) {
                                Button {
                                    onNavigate(.tree(repo: repo, refAndPath: branch.name))
                                } label: {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 6) {
                                            Text(branch.name)
                                                .anvilMono(13, weight: .bold)
                                                .foregroundStyle(palette.fg)
                                            if branch.default {
                                                StatePill("default")
                                            }
                                            if isProtectedMergeBase(branch: branch.name) {
                                                Image(systemName: "shield.lefthalf.filled")
                                                    .font(.system(size: 11))
                                                    .foregroundStyle(palette.mute)
                                                    .accessibilityLabel("Protected")
                                                    .help("Protected")
                                            }
                                        }
                                        HStack(spacing: 5) {
                                            Text(AnvilFormatter.shortSha(branch.sha))
                                                .foregroundStyle(palette.cyan)
                                            Text("\(branch.summary) · \(branch.author) · \(AnvilFormatter.ago(branch.timestamp))")
                                                .foregroundStyle(palette.mute)
                                                .lineLimit(1)
                                        }
                                        .anvilMono(11)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)

                                if !branch.default, let defaultName {
                                    Button {
                                        onNavigate(.compare(repo: repo, base: defaultName, head: branch.name, threeDot: true))
                                    } label: {
                                        HStack(spacing: 4) {
                                            Text("↑\(branch.ahead)").foregroundStyle(palette.green)
                                            Text("↓\(branch.behind)").foregroundStyle(palette.red)
                                        }
                                        .anvilMono(11, weight: .semibold)
                                    }
                                    .buttonStyle(.soft)
                                }

                                Button("Log") {
                                    onNavigate(.commits(repo: repo, gitRef: branch.name))
                                }
                                .anvilMono(11, weight: .semibold)
                                .buttonStyle(.soft)
                            }
                            .padding(.vertical, 10)

                            if branch.name != sortedBranches.last?.name {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilRows()
                }
            }
            .padding(Metrics.sheet)
        }
        .background(palette.bg)
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(store.capabilities.supportsBrowse)", load: load)
    }

    private func load() async {
        guard store.capabilities.supportsBrowse else { return }
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            branches = try await store.listBranches(repo: repo)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

/// Compare view (`base...head`) + one-click `staging -> main` Promote button and sheet,
/// matching `dist/@/views/commits.js` `renderCompare()` and `dist/@/views/promote.js`.
public struct CompareView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let base: String
    let head: String
    let threeDot: Bool
    let onNavigate: (RepoRoute) -> Void

    @State private var cmp: FfiCompare?
    @State private var openPRs: [FfiPullRequest] = []
    @State private var parsedFiles: [FfiDiffFile] = []
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var showPromoteSheet = false

    public init(
        store: AnvilAppStore,
        repo: String,
        base: String,
        head: String,
        threeDot: Bool = true,
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.base = base
        self.head = head
        self.threeDot = threeDot
        self.onNavigate = onNavigate
    }

    private var matchingOpenPR: FfiPullRequest? {
        openPRs
            .filter { $0.state == "open" && $0.headBranch == head && $0.baseBranch == base }
            .min(by: { $0.number < $1.number })
    }

    private func promoteButton(to target: String) -> some View {
        Button { showPromoteSheet = true } label: {
            Label("Promote to \(target)…", systemImage: "arrow.up.right")
                .font(.subheadline.weight(.semibold))
                .fixedSize(horizontal: false, vertical: true)
        }
        .anvilPrimary()
        .accessibilityHint("Review checks and confirm the protected branch")
    }

    public var body: some View {
        let pair = promotionPairForCompare(base: base, head: head)

        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if !store.capabilities.supportsBrowse {
                    AnvilEmptyState("compare not available on this server")
                } else if isLoading && cmp == nil {
                    AnvilLoadingView("comparing \(base)…\(head)…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if let cmp {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 6) {
                            Text(base).foregroundStyle(palette.cyan)
                            Text("←").foregroundStyle(palette.mute)
                            Text(head).foregroundStyle(palette.cyan)
                            Spacer()
                            Button("Swap") {
                                onNavigate(.compare(repo: repo, base: head, head: base, threeDot: threeDot))
                            }
                            .anvilMono(12, weight: .semibold)
                            .buttonStyle(.soft)
                        }
                        .anvilMono(15, weight: .bold)

                        HStack(spacing: 10) {
                            Text("\(AnvilFormatter.plural(cmp.aheadBy, "commit")) ahead")
                                .foregroundStyle(palette.green)
                            Text("\(cmp.behindBy) behind")
                                .foregroundStyle(palette.red)
                            if let pr = matchingOpenPR {
                                Button {
                                    onNavigate(.pullRequest(repo: repo, number: pr.number))
                                } label: {
                                    HStack(spacing: 4) {
                                        Text("#\(pr.number)").foregroundStyle(palette.link)
                                        StatePill.forState(pr.displayState)
                                    }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .anvilMono(12)
                    }
                    .anvilCard(palette)

                    if let pair, cmp.aheadBy > 0, matchingOpenPR?.draft != true {
                        ViewThatFits(in: .horizontal) {
                            HStack {
                                Label("Protected", systemImage: "shield.lefthalf.filled")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(palette.mute)
                                    .fixedSize()
                                Spacer()
                                promoteButton(to: pair.to).fixedSize()
                            }
                            promoteButton(to: pair.to)
                        }
                        .anvilCard(palette)
                    }

                    if cmp.commits.isEmpty {
                        AnvilEmptyState("\(head) has nothing \(base) doesn't")
                    } else {
                        GroupedCommitRowsView(repo: repo, commits: cmp.commits, onNavigate: onNavigate)
                    }

                    DiffViewerView(
                        store: store,
                        files: parsedFiles,
                        truncated: cmp.diffTruncated
                    )
                }
            }
            .padding(Metrics.sheet)
        }
        .background(palette.bg)
        .navigationTitle("\(base)…\(head)")
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(base):\(head):\(threeDot):\(store.capabilities.supportsBrowse)",
                  load: load, refresh: refresh)
        .sheet(isPresented: $showPromoteSheet) {
            if let pair, let cmp, matchingOpenPR?.draft != true {
                PromoteConfirmationSheet(
                    store: store,
                    repo: repo,
                    pair: pair,
                    compare: cmp,
                    existingPR: matchingOpenPR,
                    onOpenPR: { prNumber in
                        showPromoteSheet = false
                        onNavigate(.pullRequest(repo: repo, number: prNumber))
                    },
                    onCompleted: {
                        Task { await load() }
                    }
                )
            }
        }
    }

    private func load() async {
        guard store.capabilities.supportsBrowse else { return }
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            async let cmpTask = store.compare(repo: repo, base: base, head: head, threeDot: threeDot)
            async let prsTask = try? store.listPullRequests(repo: repo, openOnly: true)
            let (loadedCmp, loadedPRs) = try await (cmpTask, prsTask)
            guard !Task.isCancelled else { return }
            cmp = loadedCmp
            adopt(loadedPRs)
            parsedFiles = parseUnifiedDiff(rawDiff: loadedCmp.diff)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }

    private func refresh() async {
        guard errorMessage == nil, let cmp else { return await load() }
        async let baseMoved = store.hasMoved(repo: repo, gitRef: base, commit: cmp.baseSha)
        async let headMoved = store.hasMoved(repo: repo, gitRef: head, commit: cmp.headSha)
        async let prsTask = try? store.listPullRequests(repo: repo, openOnly: true)
        let (movedBase, movedHead, loadedPRs) = await (baseMoved, headMoved, prsTask)
        guard !Task.isCancelled else { return }
        if movedBase || movedHead { return await load() }
        adopt(loadedPRs)
    }

    private func adopt(_ loaded: [FfiPullRequest]?) {
        guard let loaded else { return }
        openPRs = loaded
        if matchingOpenPR?.draft == true { showPromoteSheet = false }
    }
}

/// One-click promotion sheet streaming live `FfiPromotionStep` updates from `AnvilFFI`.
struct PromoteConfirmationSheet: View {
    @Environment(\.anvilPalette) private var palette

    let store: AnvilAppStore
    let repo: String
    let pair: FfiPromotionPair
    let compare: FfiCompare
    let existingPR: FfiPullRequest?
    let onOpenPR: (UInt64) -> Void
    let onCompleted: () -> Void

    @State private var typed = ""
    @State private var isBusy = false
    @State private var step: FfiPromotionStep?
    @State private var errorMessage: String?

    private var isDone: Bool {
        if case .done = step { return true }
        return false
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 14) {
                Label("Promote \(pair.from) → \(pair.to)", systemImage: "lock")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(palette.fg)

                if !isDone {
                    ConfirmChecks(store: store, repo: repo, sha: compare.headSha).id(compare.headSha)

                    HStack(spacing: 6) {
                        Text(AnvilFormatter.plural(compare.aheadBy, "commit"))
                            .foregroundStyle(palette.mute)
                        Text("·").foregroundStyle(palette.mute)
                        if let existingPR {
                            Button("merges open #\(existingPR.number)") {
                                onOpenPR(existingPR.number)
                            }
                            .foregroundStyle(palette.link)
                            .buttonStyle(.plain)
                        } else {
                            Text("opens a promotion PR, then merges it")
                                .foregroundStyle(palette.mute)
                        }
                    }
                    .anvilMono(12)

                    ProtectedConfirmField(baseBranch: pair.to, typed: $typed)
                }

                if let step {
                    stepStatusRow(step)
                }

                if let errorMessage {
                    AnvilErrorBanner(errorMessage)
                }

                Spacer()

                HStack {
                    if !isDone {
                        Spacer()
                        if isBusy {
                            ProgressView().controlSize(.small)
                        }
                        Button("Promote to \(pair.to)") {
                            Task { await runPromote() }
                        }
                        .anvilMono(12, weight: .semibold)
                        .anvilPrimary()
                        .disabled(typed != pair.to || isBusy)
                    }
                }
            }
            .padding(20)
            .background(palette.bg)
            .modifier(SheetEdits(dirty: !isDone && !typed.isEmpty, pending: isBusy, label: isDone ? "Close" : "Cancel"))
            .navigationTitle("Promote")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
        }
        .presentationDetents([.medium, .large])
    }

    @ViewBuilder
    private func stepStatusRow(_ current: FfiPromotionStep) -> some View {
        switch current {
        case .find:
            Text("looking for an open promotion PR…")
                .font(.system(size: 12))
                .foregroundStyle(palette.mute)
        case .open:
            Text("opening a promotion PR…")
                .font(.system(size: 12))
                .foregroundStyle(palette.mute)
        case let .merge(prNumber):
            if errorMessage != nil && !isBusy {
                Button("#\(prNumber) still open") { onOpenPR(prNumber) }
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(palette.link)
                    .buttonStyle(.plain)
            } else {
                Text("merging #\(prNumber)…")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.mute)
            }
        case let .done(prNumber, mergeSha):
            HStack(spacing: 6) {
                Text("✓ merged").foregroundStyle(palette.green)
                Button("#\(prNumber)") { onOpenPR(prNumber) }
                    .foregroundStyle(palette.link)
                    .buttonStyle(.plain)
                if let mergeSha {
                    Text("as \(AnvilFormatter.shortSha(mergeSha))")
                        .foregroundStyle(palette.cyan)
                }
            }
            .anvilMono(13, weight: .bold)
            .frame(maxWidth: .infinity, alignment: .leading)
            .anvilCard(palette, highlighted: palette.green.opacity(0.7))
        }
    }

    private func runPromote() async {
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let merged = try await store.haptics.action(.merged) {
                try await store.promote(
                    repo: repo,
                    baseBranch: pair.to,
                    headBranch: pair.from,
                    typedConfirmation: typed
                ) { nextStep in
                    self.step = nextStep
                }
            }
            if !isDone {
                step = .done(prNumber: merged.number, mergeSha: merged.mergeSha)
            }
            onCompleted()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
