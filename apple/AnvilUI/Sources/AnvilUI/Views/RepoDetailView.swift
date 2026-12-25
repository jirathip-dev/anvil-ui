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

    private var tab: Binding<RepoSection> { store.haptics.tab($section) }

    private var visibleSections: [RepoSection] {
        RepoSection.visible(for: store.capabilities)
    }

    private var info: FfiRepoInfo? {
        store.repoInfo(named: repo)
    }

    private func badgeCount(for sec: RepoSection) -> UInt64 {
        switch sec {
        case .pulls where !store.reposAreSaved: info?.openPrs ?? 0
        case .issues where !store.reposAreSaved: info?.openIssues ?? 0
        default: 0
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            sectionBar
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(palette.bg)

            if section == .code, let statsReport = store.repoStatsStrip[repo] {
                LanguageStripView(report: statsReport) {
                    tab.wrappedValue = .stats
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
                        .id(repo)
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
        .task(id: "\(repo):\(info?.defaultBranch ?? ""):\(store.capabilities.supportsStats):\(section == .code)") {
            guard section == .code else { return }
            await store.loadStatsStripIfNeeded(repo: repo)
        }
    }

    private var sectionBar: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 4) {
                ForEach(visibleSections) { sectionButton($0, compact: false) }
            }
            .fixedSize(horizontal: true, vertical: false)
            HStack(spacing: 4) {
                ForEach(visibleSections.filter { [.code, .pulls, .issues].contains($0) }) {
                    sectionButton($0, compact: true)
                }
                Spacer(minLength: 0)
                let more = visibleSections.filter { ![.code, .pulls, .issues].contains($0) }
                Menu {
                    ForEach(more) { item in
                        Button { tab.wrappedValue = item } label: { Label(item.title, systemImage: item.systemImage) }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(more.contains(section) ? section.title : "More")
                        Image(systemName: "chevron.down").imageScale(.small)
                    }
                    .foregroundStyle(more.contains(section) ? palette.link : palette.mute)
                    .frame(minHeight: 44)
                }
            }
            .font(.subheadline.weight(.medium))
            .fixedSize(horizontal: true, vertical: false)
            Menu {
                ForEach(visibleSections) { item in
                    Button { tab.wrappedValue = item } label: { Label(item.title, systemImage: item.systemImage) }
                }
            } label: {
                Label(section.title, systemImage: "chevron.down").frame(minHeight: 44)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func sectionButton(_ item: RepoSection, compact: Bool) -> some View {
        let active = section == item
        let count = badgeCount(for: item)
        return Button { tab.wrappedValue = item } label: {
            HStack(spacing: 5) {
                if !compact { Image(systemName: item.systemImage).imageScale(.small) }
                Text(item.title)
                if count > 0, !compact { Text("\(count)").monospacedDigit() }
            }
            .font(.subheadline.weight(active ? .semibold : .medium))
            .foregroundStyle(active ? palette.link : palette.mute)
            .padding(.horizontal, compact ? 7 : 10)
            .padding(.vertical, 7)
            .background(active ? palette.link.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(active ? .isSelected : [])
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
            IssueDetailView(store: store, repo: repo, number: number, onNavigate: onNavigate)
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
