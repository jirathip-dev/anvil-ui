import AnvilFFI
import SwiftUI

/// Repos dashboard matching `dist/@/views/repos.js` — sorted by last activity, filterable by name.
public struct ReposView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let onSelectRepo: (String) -> Void

    @State private var query = ""

    public init(store: AnvilAppStore, onSelectRepo: @escaping (String) -> Void) {
        self.store = store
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
                        Task { await store.refreshTopLevel() }
                    }
                }

                FilterFieldBar(text: $query, placeholder: "filter repos")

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
                    .anvilCard(palette)
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable {
            await store.refreshTopLevel()
        }
    }
}

struct RepoSummaryRow: View {
    @Environment(\.anvilPalette) private var palette
    let repo: FfiRepoInfo
    let lastActivity: Int64?

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(repo.name)
                        .anvilMono(14, weight: .bold)
                        .foregroundStyle(palette.fg)
                    Text(repo.defaultBranch)
                        .anvilMono(11)
                        .foregroundStyle(palette.cyan)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .background(palette.bg, in: Capsule())
                }
                Text("\(AnvilFormatter.plural(repo.openPrs, "pr")) · \(AnvilFormatter.plural(repo.openIssues, "issue"))")
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
            }
            Spacer()
            if let lastActivity {
                Text(AnvilFormatter.ago(lastActivity))
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
            }
            Image(systemName: "chevron.right")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(palette.mute)
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
    }
}
