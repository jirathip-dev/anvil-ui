import AnvilFFI
import SwiftUI

/// Grouped commit list reusable by both `CommitsLogView` and `CompareView`.
struct GroupedCommitRowsView: View {
    @Environment(\.anvilPalette) private var palette
    let repo: String
    let commits: [FfiCommitSummary]
    let onNavigate: (RepoRoute) -> Void

    private struct DayGroup: Identifiable {
        let id: String
        let commits: [FfiCommitSummary]
    }

    private var groups: [DayGroup] {
        var order: [String] = []
        var map: [String: [FfiCommitSummary]] = [:]
        for c in commits {
            let day = AnvilFormatter.utcDay(c.authorTime)
            if map[day] == nil { order.append(day) }
            map[day, default: []].append(c)
        }
        return order.compactMap { day in
            map[day].map { DayGroup(id: day, commits: $0) }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(groups) { group in
                Text(group.id)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(palette.mute)
                VStack(spacing: 0) {
                    ForEach(group.commits, id: \.sha) { commit in
                        Button {
                            onNavigate(.commit(repo: repo, sha: commit.sha))
                        } label: {
                            HStack(alignment: .top, spacing: 10) {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(commit.summary)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(palette.fg)
                                        .multilineTextAlignment(.leading)
                                    Text("\(commit.authorName) · \(AnvilFormatter.ago(commit.authorTime))")
                                        .font(.caption)
                                        .foregroundStyle(palette.mute)
                                }
                                Spacer()
                                Text(commit.shortSha.isEmpty ? AnvilFormatter.shortSha(commit.sha) : commit.shortSha)
                                    .anvilMono(12)
                                    .foregroundStyle(palette.cyan)
                            }
                            .padding(.vertical, 9)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        if commit.sha != group.commits.last?.sha {
                            Divider().overlay(palette.line)
                        }
                    }
                }
                .anvilRows()
            }
        }
    }
}

/// Commit history log matching `renderCommits` in `dist/@/views/commits.js`.
public struct CommitsLogView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let gitRef: String?
    let onNavigate: (RepoRoute) -> Void

    @State private var currentRef: String?
    @State private var skip: UInt32 = 0
    @State private var log: FfiCommitLog?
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
        self._currentRef = State(initialValue: gitRef)
    }

    private var activeRef: String? {
        currentRef ?? gitRef ?? store.repoInfo(named: repo)?.defaultBranch
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                if !store.capabilities.supportsBrowse {
                    AnvilEmptyState("commits not available on this server")
                } else if isLoading && log == nil {
                    AnvilLoadingView("loading commits…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if let log, let ref = activeRef {
                    HStack(spacing: 8) {
                        BranchPickerMenu(
                            currentRef: ref,
                            branches: store.repoInfo(named: repo)?.branches ?? [ref]
                        ) { newRef in
                            currentRef = newRef
                            skip = 0
                        }
                        Spacer()
                        Button("Code") {
                            onNavigate(.tree(repo: repo, refAndPath: ref))
                        }
                        .anvilMono(12, weight: .semibold)
                        .buttonStyle(.soft)
                    }

                    if log.commits.isEmpty {
                        AnvilEmptyState("no commits")
                    } else {
                        GroupedCommitRowsView(repo: repo, commits: log.commits, onNavigate: onNavigate)
                    }

                    if skip > 0 || log.hasMore {
                        HStack {
                            if skip > 0 {
                                Button("Newer") {
                                    skip = skip >= 50 ? skip - 50 : 0
                                }
                                .anvilMono(12, weight: .semibold)
                                .buttonStyle(.soft)
                            }
                            Spacer()
                            if log.hasMore {
                                Button("Older") {
                                    skip += 50
                                }
                                .anvilMono(12, weight: .semibold)
                                .buttonStyle(.soft)
                            }
                        }
                    }
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .navigationTitle("Commits")
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(activeRef ?? ""):\(skip):\(store.capabilities.supportsBrowse)",
                  load: load, refresh: refresh)
    }

    private func refresh() async {
        if errorMessage == nil, let log,
           await !store.hasMoved(repo: repo, gitRef: log.gitRef, commit: log.commit) { return }
        await load()
    }

    private func load() async {
        guard store.capabilities.supportsBrowse, let ref = activeRef else { return }
        let page = skip
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            let loaded = try await store.listCommits(repo: repo, gitRef: ref, skip: page, limit: 50)
            guard ref == activeRef, page == skip else { return }
            log = loaded
        } catch {
            guard ref == activeRef, page == skip else { return }
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

/// Single commit view matching `renderCommit` in `dist/@/views/commits.js`.
public struct CommitDetailView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let sha: String
    let onNavigate: (RepoRoute) -> Void

    @State private var detail: FfiCommitDetail?
    @State private var parsedFiles: [FfiDiffFile] = []
    @State private var isLoading = false
    @State private var errorMessage: String?

    public init(store: AnvilAppStore, repo: String, sha: String, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.repo = repo
        self.sha = sha
        self.onNavigate = onNavigate
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if !store.capabilities.supportsBrowse {
                    AnvilEmptyState("commits not available on this server")
                } else if isLoading && detail == nil {
                    AnvilLoadingView("loading commit…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if let detail {
                    let c = detail.commit
                    VStack(alignment: .leading, spacing: 8) {
                        Text(c.summary)
                            .font(.system(size: 16, weight: .bold))
                            .foregroundStyle(palette.fg)

                        HStack(spacing: 8) {
                            Text(c.authorName).foregroundStyle(palette.fg)
                            Text("· \(AnvilFormatter.ago(c.authorTime))").foregroundStyle(palette.mute)
                            Spacer()
                            Button("Browse") {
                                onNavigate(.tree(repo: repo, refAndPath: c.sha))
                            }
                            .anvilMono(12, weight: .semibold)
                            .buttonStyle(.soft)
                        }
                        .anvilMono(12)

                        Text(c.sha)
                            .font(.caption)
                            .foregroundStyle(palette.cyan)
                            .textSelection(.enabled)

                        if !c.parents.isEmpty {
                            HStack(spacing: 8) {
                                Text("parent").font(.caption).foregroundStyle(palette.mute)
                                ForEach(c.parents, id: \.self) { parent in
                                    Button(AnvilFormatter.shortSha(parent)) {
                                        onNavigate(.commit(repo: repo, sha: parent))
                                    }
                                    .anvilMono(11, weight: .semibold)
                                    .foregroundStyle(palette.link)
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                    }
                    .anvilCard(palette)

                    let trimmedBody = c.body.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmedBody.isEmpty {
                        Text(trimmedBody)
                            .anvilMono(12)
                            .foregroundStyle(palette.fg)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .anvilCard(palette)
                    }

                    DiffViewerView(
                        store: store,
                        files: parsedFiles,
                        truncated: detail.diffTruncated
                    )
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .navigationTitle(AnvilFormatter.shortSha(sha))
        .task(id: "\(repo):\(sha):\(store.capabilities.supportsBrowse)") {
            await load()
        }
    }

    private func load() async {
        guard store.capabilities.supportsBrowse else { return }
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            let loaded = try await store.getCommit(repo: repo, sha: sha)
            detail = loaded
            parsedFiles = parseUnifiedDiff(rawDiff: loaded.diff)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
