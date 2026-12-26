import AnvilFFI
import SwiftUI

/// Repos dashboard matching `dist/@/views/repos.js` — sorted by last activity, filterable by name.
public struct ReposView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let onOpenPull: (RepoRoute) -> Void
    let onSelectRepo: (String) -> Void

    @State private var query = ""
    @State private var failing: FailingPulls?

    public init(
        store: AnvilAppStore,
        onOpenPull: @escaping (RepoRoute) -> Void,
        onSelectRepo: @escaping (String) -> Void
    ) {
        self.store = store
        self.onOpenPull = onOpenPull
        self.onSelectRepo = onSelectRepo
    }

    private var filteredRepos: [FfiRepoInfo] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let sorted = store.sortedRepos
        guard !needle.isEmpty else { return sorted }
        return sorted.filter { $0.name.lowercased().contains(needle) }
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                if let error = store.lastError {
                    AnvilErrorBanner(error) {
                        Task { await store.refreshLists() }
                    }
                }

                if let failing, failing.connection == store.connection {
                    NeedsLookSection(failing: failing.known, retry: { Task { await loadFailing() } }, onOpen: onOpenPull)
                }

                FilterFieldBar(text: $query, placeholder: "filter repos")

                if store.reposAreSaved { SavedListNote() }

                if store.isLoadingRepos && store.repos.isEmpty {
                    AnvilLoadingView("loading repos…")
                } else if filteredRepos.isEmpty {
                    AnvilEmptyState(store.repos.isEmpty ? "no repos" : "no matching repos")
                } else {
                    let activity = store.lastActivityByRepo
                    VStack(spacing: 0) {
                        ForEach(filteredRepos, id: \.name) { repo in
                            Button {
                                onSelectRepo(repo.name)
                            } label: {
                                RepoSummaryRow(repo: repo, lastActivity: activity[repo.name])
                            }
                            .buttonStyle(.plain)

                            if repo.name != filteredRepos.last?.name {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilRows()
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable {
            async let pulls: Void = loadFailing()
            await store.refreshLists()
            await pulls
        }
        .liveLoad(store, id: "repos", load: loadFailing)
    }

    private func loadFailing() async {
        if let loaded = await store.loadFailingPulls() { failing = loaded }
    }
}

/// Marks a repo list that the server has not confirmed yet.
struct SavedListNote: View {
    @Environment(\.anvilPalette) private var palette

    var body: some View {
        Text(savedListNote()).font(.caption).foregroundStyle(palette.mute)
    }
}

struct RepoSummaryRow: View {
    @Environment(\.anvilPalette) private var palette
    let repo: FfiRepoInfo
    let lastActivity: Int64?

    var body: some View {
        HStack(alignment: .center, spacing: Metrics.inline) {
            VStack(alignment: .leading, spacing: 5) {
                Text(repo.name).font(.body.weight(.semibold)).foregroundStyle(palette.fg)
                HStack(spacing: Metrics.row) {
                    if !repo.defaultBranch.isEmpty {
                        InlineFact("arrow.triangle.branch", repo.defaultBranch).foregroundStyle(palette.cyan)
                    }
                    InlineFact("arrow.triangle.pull", AnvilFormatter.plural(repo.openPrs, "PR")).help("Open pull requests")
                    InlineFact("circle.circle", AnvilFormatter.plural(repo.openIssues, "issue")).help("Open issues")
                }
                .foregroundStyle(palette.mute)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 0)
            if let lastActivity {
                Text(AnvilFormatter.ago(lastActivity)).font(.caption).foregroundStyle(palette.mute)
            }
            Image(systemName: "chevron.right").font(.caption2.weight(.semibold)).foregroundStyle(palette.mute)
        }
        .padding(.vertical, Metrics.row)
        .contentShape(Rectangle())
    }
}
