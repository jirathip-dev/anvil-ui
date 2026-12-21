import AnvilFFI
import SwiftUI

/// Repository hub showing the capability-gated section bar, optional language strip,
/// and the active repository section (Code, PRs, Issues, Commits, Branches, Stats, Settings).
public struct RepoDetailView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let onNavigate: (RepoRoute) -> Void

    @State private var section: RepoSection = .pulls

    public init(store: AnvilAppStore, repo: String, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.repo = repo
        self.onNavigate = onNavigate
    }

    private var visibleSections: [RepoSection] {
        RepoSection.visible(for: store.capabilities)
    }

    private var info: FfiRepoInfo? {
        store.repoInfo(named: repo)
    }

    private func badgeCount(for sec: RepoSection) -> UInt64 {
        switch sec {
        case .pulls: info?.openPrs ?? 0
        case .issues: info?.openIssues ?? 0
        default: 0
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            sectionBar
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(palette.bg)

            if section != .stats, let statsReport = store.repoStatsStrip[repo] {
                LanguageStripView(report: statsReport) {
                    section = .stats
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
                .background(palette.bg)
            }

            Divider().overlay(palette.line)

            Group {
                switch section {
                case .code:
                    CodeTreeView(store: store, repo: repo, onNavigate: onNavigate)
                case .pulls:
                    PullRequestsView(store: store, repo: repo, onNavigate: onNavigate)
                case .issues:
                    IssuesView(store: store, repo: repo, onNavigate: onNavigate)
                case .commits:
                    CommitsLogView(store: store, repo: repo, onNavigate: onNavigate)
                case .branches:
                    BranchesView(store: store, repo: repo, onNavigate: onNavigate)
                case .stats:
                    StatsView(store: store, repo: repo, onNavigate: onNavigate)
                case .settings:
                    RepoSettingsView(store: store, repo: repo)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(palette.bg)
        .navigationTitle(repo)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            if store.capabilities.supportsBrowse {
                ToolbarItem(placement: .automatic) {
                    Button {
                        onNavigate(.search(repo: repo))
                    } label: {
                        Image(systemName: "magnifyingglass")
                    }
                    .accessibilityLabel("Search \(repo)")
                }
            }
        }
        .onAppear {
            store.selectedRepoName = repo
            if !visibleSections.contains(section) {
                section = visibleSections.first ?? .pulls
            }
        }
        .onChange(of: store.capabilities) { _, caps in
            let allowed = RepoSection.visible(for: caps)
            if !allowed.contains(section) {
                section = allowed.first ?? .pulls
            }
        }
        .task(id: "\(repo):\(store.capabilities.supportsStats)") {
            await store.loadStatsStripIfNeeded(repo: repo)
        }
    }

    private var sectionBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(visibleSections) { sec in
                    let active = section == sec
                    let count = badgeCount(for: sec)
                    Button {
                        section = sec
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: sec.systemImage)
                                .font(.system(size: 11, weight: .semibold))
                            Text(sec.title)
                                .font(.system(size: 12, weight: active ? .bold : .medium))
                            if count > 0 {
                                Text("\(count)")
                                    .anvilMono(11, weight: .bold)
                                    .foregroundStyle(active ? palette.bg : palette.red)
                            }
                        }
                        .foregroundStyle(active ? palette.bg : palette.fg)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            active ? palette.accent : palette.card,
                            in: Capsule()
                        )
                        .overlay(
                            Capsule()
                                .strokeBorder(active ? Color.clear : palette.line, lineWidth: 1)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }
}

/// Shared destination resolver for every pushed `RepoRoute` across iPhone & iPad navigation stacks.
struct RepoRouteDestinationView: View {
    let store: AnvilAppStore
    let route: RepoRoute
    let onNavigate: (RepoRoute) -> Void

    var body: some View {
        switch route {
        case let .tree(repo, refAndPath):
            CodeTreeView(store: store, repo: repo, refAndPath: refAndPath, onNavigate: onNavigate)
                .navigationTitle(refAndPath)
        case let .blob(repo, refAndPath, highlightLine):
            CodeBlobView(store: store, repo: repo, refAndPath: refAndPath, highlightLine: highlightLine, onNavigate: onNavigate)
        case let .pullRequest(repo, number, initialTab, focusFile):
            PullRequestDetailView(
                store: store,
                repo: repo,
                number: number,
                initialTab: initialTab,
                focusFile: focusFile,
                onNavigate: onNavigate
            )
        case let .issue(repo, number):
            IssueDetailView(store: store, repo: repo, number: number)
        case let .commits(repo, gitRef):
            CommitsLogView(store: store, repo: repo, gitRef: gitRef, onNavigate: onNavigate)
        case let .commit(repo, sha):
            CommitDetailView(store: store, repo: repo, sha: sha, onNavigate: onNavigate)
        case let .compare(repo, base, head, threeDot):
            CompareView(store: store, repo: repo, base: base, head: head, threeDot: threeDot, onNavigate: onNavigate)
        case let .stats(repo, gitRef):
            StatsView(store: store, repo: repo, gitRef: gitRef, onNavigate: onNavigate)
                .navigationTitle("Stats · \(repo)")
        case let .search(repo, initialQuery):
            SearchView(store: store, repo: repo, initialQuery: initialQuery, onNavigate: onNavigate)
        }
    }
}
