import AnvilFFI
import SwiftUI

public struct PullRequestsView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let onNavigate: (RepoRoute) -> Void

    @State private var openOnly = true
    @State private var query = ""
    @State private var prs: [FfiPullRequest] = []
    @State private var checksBySha: [String: [FfiCheckRun]] = [:]
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var showNewPR = false
    @State private var offers = MergeOffers()
    @State private var mergeTarget: MergeTarget?

    public init(store: AnvilAppStore, repo: String, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.repo = repo
        self.onNavigate = onNavigate
    }

    private var filtered: [FfiPullRequest] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return prs }
        return prs.filter { pr in
            let haystack = "#\(pr.number) \(pr.title) \(pr.labels.joined(separator: " ")) \(pr.headBranch)".lowercased()
            return haystack.contains(needle)
        }
    }

    public var body: some View {
        SwipeCard(items: errorMessage == nil ? filtered : [], id: \.number) {
            header
        } row: { pr in
            Button {
                onNavigate(.pullRequest(repo: repo, number: pr.number))
            } label: {
                row(pr)
            }
            .buttonStyle(.plain)
            .modifier(actions(pr))
        }
        .background(palette.bg)
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(openOnly)", load: load)
        .task(id: repo) { await offers.follow(store, repo: repo) }
        .sheet(isPresented: $showNewPR) {
            NewPullRequestSheet(store: store, repo: repo) { created in
                Task { await load() }
                onNavigate(.pullRequest(repo: repo, number: created.number))
            }
        }
        .sheet(item: $mergeTarget) { target in
            let reload = { _ = Task { await load() } }
            MergePullRequestSheet(store: store, target: target, onMerged: { _ in }, onLoadNewCommits: reload, onRefused: reload)
        }
    }

    @ViewBuilder
    private var header: some View {
        HStack(spacing: Metrics.inline) {
            Picker("State", selection: $openOnly) {
                Text("Open").tag(true)
                Text("All").tag(false)
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 180)

            Spacer()

            Button {
                showNewPR = true
            } label: {
                Label("New PR", systemImage: "plus")
                    .font(.system(size: 12, weight: .semibold))
            }
            .anvilPrimary()
        }

        if !prs.isEmpty {
            FilterFieldBar(text: $query, placeholder: "Filter pull requests")
        }

        if isLoading && prs.isEmpty {
            AnvilLoadingView("loading pull requests…")
        } else if let errorMessage {
            AnvilErrorBanner(errorMessage) {
                Task { await load() }
            }
        } else if filtered.isEmpty {
            AnvilEmptyState(openOnly ? "no open prs" : "no prs")
        }
    }

    private func actions(_ pr: FfiPullRequest) -> PullRequestActions {
        let runs = checksBySha[pr.headSha]
        let target = MergeTarget(pr: pr, checks: HeadChecks(runs: runs, loading: false))
        return PullRequestActions(
            files: { onNavigate(.pullRequest(repo: repo, number: pr.number, initialTab: .files)) },
            merge: offers.allows(pr, runs: runs) ? { mergeTarget = target } : nil
        )
    }

    private func row(_ pr: FfiPullRequest) -> some View {
        WorkRow(mark: pullMark(state: pr.displayState), name: "#\(pr.number)", title: pr.title,
                age: AnvilFormatter.ago(pr.updatedAt), checks: checksBySha[pr.headSha] ?? [],
                live: store.connectionState == .live && pr.state == "open") {
            if let issue = pr.issue {
                InlineFact("circle.circle", "#\(issue)").layoutPriority(1).help("Linked issue")
            }
            Label("\(pr.headBranch) → \(pr.baseBranch)", systemImage: "arrow.triangle.branch")
                .truncationMode(.middle)
        }
    }

    private func load() async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            prs = try await store.listPullRequests(repo: repo, openOnly: openOnly)
            // Match Web UI bound: fetch checks only for up to 30 open PRs.
            let rows = await withTaskGroup(of: FfiShownPull?.self, returning: [FfiShownPull].self) { group in
                for pr in prs.filter({ $0.state == "open" }).prefix(30) {
                    group.addTask { await loadChecks(pr) }
                }
                var rows: [FfiShownPull] = []
                for await case let row? in group { rows.append(row) }
                return rows
            }
            guard !Task.isCancelled else { return }
            offers.update(rows)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }

    private func loadChecks(_ pr: FfiPullRequest) async -> FfiShownPull? {
        guard let runs = try? await store.listChecks(repo: repo, sha: pr.headSha) else { return nil }
        checksBySha[pr.headSha] = runs
        return FfiShownPull(pr: pr, runs: runs)
    }
}

struct NewPullRequestSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let repo: String
    let onCreated: (FfiPullRequest) -> Void

    @State private var headBranch = ""
    @State private var baseBranch = ""
    @State private var issueText = ""
    @State private var title = ""
    @State private var bodyText = ""
    @State private var isBusy = false
    @State private var errorMessage: String?

    var body: some View {
        let branches = store.repoInfo(named: repo)?.branches ?? []
        let form = validatePrForm(head: headBranch, base: baseBranch, title: title, issue: issueText)
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Metrics.row) {
                    HStack(spacing: Metrics.inline) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Target").font(.caption).foregroundStyle(palette.mute)
                            BranchPickerMenu(currentRef: baseBranch, branches: branches) {
                                baseBranch = $0
                            }
                        }
                        Image(systemName: "arrow.left").foregroundStyle(palette.mute)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Source").font(.caption).foregroundStyle(palette.mute)
                            BranchPickerMenu(currentRef: headBranch, branches: branches) {
                                headBranch = $0
                            }
                        }
                    }

                    TextField("Title", text: $title)
                        .font(.system(size: 14, weight: .semibold))
                        .padding(10)
                        .sunk()

                    TextField("Linked issue # (optional)", text: $issueText)
                        .font(.system(size: 13))
                        #if os(iOS)
                        .keyboardType(.numberPad)
                        #endif
                        .padding(10)
                        .sunk()

                    if let detail = form.error, !headBranch.isEmpty || !issueText.isEmpty {
                        Text(detail).font(.caption).foregroundStyle(palette.mute)
                    }
                    MarkdownComposerView(
                        text: $bodyText,
                        scope: store.markdownScope(repo: repo),
                        placeholder: "description (markdown)",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 120
                    ) {
                        EmptyView()
                    }
                }
                .disabled(isBusy)
                .padding(Metrics.sheet)
            }
            .background(palette.bg)
            .navigationTitle("New PR · \(repo)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .modifier(SheetEdits(
                dirty: !headBranch.isEmpty || !issueText.isEmpty || !title.isEmpty || !bodyText.isEmpty
                    || (!baseBranch.isEmpty && baseBranch != (store.repoInfo(named: repo)?.defaultBranch ?? "staging")),
                pending: isBusy
            ))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        Task { await submit() }
                    }
                    .disabled(isBusy || form.error != nil)
                }
            }
            .onAppear {
                let info = store.repoInfo(named: repo)
                if baseBranch.isEmpty { baseBranch = info?.defaultBranch ?? "staging" }
            }
        }
    }

    private func submit() async {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let form = validatePrForm(head: headBranch, base: baseBranch, title: trimmed, issue: issueText)
        guard !isBusy, form.error == nil else { return }
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let pr = try await store.haptics.action(.created) {
                try await store.createPullRequest(
                    repo: repo,
                    issue: form.issue,
                    headBranch: headBranch,
                    baseBranch: baseBranch,
                    title: trimmed,
                    body: bodyText
                )
            }
            onCreated(pr)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
