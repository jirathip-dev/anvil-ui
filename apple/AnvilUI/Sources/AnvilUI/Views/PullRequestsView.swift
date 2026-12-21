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
                    .buttonStyle(.borderedProminent)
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
                                HStack(alignment: .top, spacing: 10) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 5) {
                                            Text("#\(pr.number)")
                                                .anvilMono(13)
                                                .foregroundStyle(palette.mute)
                                            Text(pr.title)
                                                .font(.system(size: 13, weight: .semibold))
                                                .foregroundStyle(palette.fg)
                                        }
                                        .multilineTextAlignment(.leading)

                                        LabelPillsView(pr.labels)

                                        HStack(spacing: 6) {
                                            Text("\(pr.headBranch) → \(pr.baseBranch)")
                                                .foregroundStyle(palette.cyan)
                                            Text("· \(AnvilFormatter.ago(pr.updatedAt))")
                                                .foregroundStyle(palette.mute)
                                            if let runs = checksBySha[pr.headSha] {
                                                CheckDotsView(runs: runs)
                                            }
                                        }
                                        .anvilMono(11)
                                    }
                                    Spacer()
                                    StatePill.forState(pr.state)
                                }
                                .padding(.vertical, 10)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if pr.number != filtered.last?.number {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilCard(palette)
                }
            }
            .padding(16)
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
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Base").anvilMono(11).foregroundStyle(palette.mute)
                            BranchPickerMenu(currentRef: baseBranch.isEmpty ? "staging" : baseBranch, branches: branches) {
                                baseBranch = $0
                            }
                        }
                        Image(systemName: "arrow.left").foregroundStyle(palette.mute)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Head").anvilMono(11).foregroundStyle(palette.mute)
                            BranchPickerMenu(currentRef: headBranch.isEmpty ? "branch" : headBranch, branches: branches) {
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
                .padding(16)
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
                    .disabled(isBusy || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || headBranch.isEmpty || baseBranch.isEmpty)
                }
            }
            .onAppear {
                let info = store.repoInfo(named: repo)
                baseBranch = info?.defaultBranch ?? "staging"
                headBranch = info?.branches.first(where: { $0 != baseBranch }) ?? baseBranch
            }
        }
    }

    private func submit() async {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let issueNum = UInt64(issueText.trimmingCharacters(in: .whitespacesAndNewlines))
            let pr = try await store.createPullRequest(
                repo: repo,
                issue: issueNum,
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
