import AnvilFFI
import SwiftUI

/// Pull Request list matching `dist/@/views/prs.js` with Open/All, filter, check dots, and New PR sheet.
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
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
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
                    FilterFieldBar(text: $query, placeholder: "filter prs")
                }

                if isLoading && prs.isEmpty {
                    AnvilLoadingView("loading pull requests…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if filtered.isEmpty {
                    AnvilEmptyState(openOnly ? "no open prs" : "no prs")
                } else {
                    VStack(spacing: 0) {
                        ForEach(filtered, id: \.number) { pr in
                            Button {
                                onNavigate(.pullRequest(repo: repo, number: pr.number))
                            } label: {
                                row(pr)
                            }
                            .buttonStyle(.plain)

                            if pr.number != filtered.last?.number {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                }
            }
            .padding(Metrics.sheet)
        }
        .background(palette.bg)
        .refreshable { await load() }
        .task(id: "\(repo):\(openOnly):\(store.liveRefreshToken)") {
            await load()
        }
        .sheet(isPresented: $showNewPR) {
            NewPullRequestSheet(store: store, repo: repo) { created in
                Task { await load() }
                onNavigate(.pullRequest(repo: repo, number: created.number))
            }
        }
    }

    private func row(_ pr: FfiPullRequest) -> some View {
        let runs = checksBySha[pr.headSha] ?? []
        let counts = summarizeCheckRuns(runs: runs)
        return VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
                Text(pr.title).font(.body.weight(.semibold)).foregroundStyle(palette.fg)
                Spacer(minLength: 0)
                StatePill.forState(pr.displayState)
            }
            HStack(spacing: Metrics.inline) {
                InlineFact("arrow.triangle.pull", "#\(pr.number)").foregroundStyle(palette.link)
                InlineFact("arrow.triangle.branch", "\(pr.headBranch) → \(pr.baseBranch)")
                    .foregroundStyle(palette.cyan)
                Text(AnvilFormatter.ago(pr.updatedAt)).font(.caption).foregroundStyle(palette.mute).fixedSize()
            }
            if !runs.isEmpty || pr.issue != nil || !pr.labels.isEmpty {
                HStack(spacing: Metrics.inline) {
                    if let issue = pr.issue {
                        InlineFact("circle.circle", "#\(issue)").foregroundStyle(palette.link)
                    }
                    CheckActivity(runs: runs, live: store.connectionState == .live && pr.state == "open")
                    if counts.bad > 0 {
                        InlineFact("exclamationmark.circle", "\(counts.bad) failed").foregroundStyle(palette.red)
                    } else {
                        CheckDotsView(summary: counts)
                    }
                    LabelPillsView(pr.labels)
                }
            }
        }
        .multilineTextAlignment(.leading)
        .padding(.vertical, Metrics.row)
        .contentShape(Rectangle())
    }

    private func load() async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            let loaded = try await store.listPullRequests(repo: repo, openOnly: openOnly)
            prs = loaded
            // Match Web UI bound: fetch checks only for up to 30 open PRs.
            let shas = Array(Set(loaded.filter { $0.state == "open" }.prefix(30).map(\.headSha)))
            await withTaskGroup(of: (String, [FfiCheckRun]?).self) { group in
                for sha in shas {
                    group.addTask {
                        let runs = try? await store.listChecks(repo: repo, sha: sha)
                        return (sha, runs)
                    }
                }
                for await (sha, runs) in group {
                    if let runs {
                        checksBySha[sha] = runs
                    }
                }
            }
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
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
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 10) {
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
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    TextField("Linked issue # (optional)", text: $issueText)
                        .font(.system(size: 13))
                        #if os(iOS)
                        .keyboardType(.numberPad)
                        #endif
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    if let detail = form.error, !headBranch.isEmpty || !issueText.isEmpty {
                        Text(detail).font(.caption).foregroundStyle(palette.amber)
                    }
                    MarkdownComposerView(
                        text: $bodyText,
                        placeholder: "description (markdown)",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 120
                    ) {
                        EmptyView()
                    }
                }
                .padding(Metrics.sheet)
            }
            .background(palette.bg)
            .navigationTitle("New PR · \(repo)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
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
            let pr = try await store.createPullRequest(
                repo: repo,
                issue: form.issue,
                headBranch: headBranch,
                baseBranch: baseBranch,
                title: trimmed,
                body: bodyText
            )
            onCreated(pr)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
