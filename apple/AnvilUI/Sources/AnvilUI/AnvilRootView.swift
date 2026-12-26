import AnvilFFI
import SwiftUI

/// Adaptive root shell for iPhone (TabView + NavigationStack) and iPad (NavigationSplitView).
public struct AnvilRootView: View {
    @Environment(\.colorScheme) private var systemColorScheme
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.scenePhase) private var scenePhase

    let store: AnvilAppStore

    @State private var phoneTab: PhoneTab = .repos
    @State private var reposPath = NavigationPath()
    @State private var eventsPath = NavigationPath()
    @State private var searchPath = NavigationPath()
    @State private var padSidebarSelection: PadSidebarItem? = .events
    @State private var padDetailPath = NavigationPath()
    @State private var showSettings = false
    @State private var showGlobalSearch = false
    @State private var hasConnected = false

    public init(store: AnvilAppStore) {
        self.store = store
    }

    private enum PhoneTab: Hashable {
        case repos
        case events
        case search
    }

    private enum PadSidebarItem: Hashable {
        case events
        case search
        case repo(String)
    }

    private var palette: AnvilPalette {
        AnvilPalette.resolve(store.preferences.scheme, system: systemColorScheme)
    }

    private var useSplitView: Bool {
        #if os(macOS)
        return true
        #else
        return sizeClass == .regular
        #endif
    }

    public var body: some View {
        Group {
            if useSplitView {
                padSplitShell
            } else {
                phoneTabShell
            }
        }
        .environment(\.anvilPalette, palette)
        .preferredColorScheme(store.preferences.scheme.preferredColorScheme)
        .tint(palette.link)
        .softEdges()
        .modifier(HapticFeedback(haptics: store.haptics))
        .background {
            // Command-K stays registered whether or not a search button is in the toolbar.
            Button("Search", action: openSearch)
                .keyboardShortcut("k", modifiers: .command)
                .disabled(!store.capabilities.supportsBrowse)
                .opacity(0)
                .frame(width: 0, height: 0)
                .accessibilityHidden(true)
        }
        .sheet(isPresented: $showSettings) {
            AppSettingsSheet(store: store)
                .environment(\.anvilPalette, palette)
                .preferredColorScheme(store.preferences.scheme.preferredColorScheme)
        }
        .sheet(isPresented: $showGlobalSearch) {
            NavigationStack {
                SearchView(store: store, repo: store.selectedRepoName) { route in
                    showGlobalSearch = false
                    pushRoute(route)
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { showGlobalSearch = false }
                    }
                }
            }
            .environment(\.anvilPalette, palette)
            .preferredColorScheme(store.preferences.scheme.preferredColorScheme)
        }
        .environment(store)
        .task {
            guard !hasConnected else { return }
            hasConnected = true
            await store.connect()
        }
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active:
                if hasConnected {
                    Task { await store.handleSceneActive() }
                }
            case .background:
                store.pauseLiveStream()
            case .inactive:
                break
            @unknown default:
                break
            }
        }
    }

    // MARK: - iPhone Shell (Compact)

    private var phoneTabShell: some View {
        TabView(selection: store.haptics.tab($phoneTab)) {
            NavigationStack(path: $reposPath) {
                ReposView(store: store) { pull in
                    reposPath.append(pull)
                } onSelectRepo: { repoName in
                    reposPath.append(repoName)
                }
                .navigationTitle("Repositories")
                .toolbar { globalToolbarItems }
                .navigationDestination(for: String.self) { repoName in
                    RepoDetailView(store: store, repo: repoName) { route in
                        reposPath.append(route)
                    }
                }
                .navigationDestination(for: RepoRoute.self) { route in
                    RepoRouteDestinationView(store: store, route: route) { next in
                        reposPath.append(next)
                    }
                }
            }
            .tabItem {
                Label("Repos", systemImage: "books.vertical")
            }
            .tag(PhoneTab.repos)

            NavigationStack(path: $eventsPath) {
                EventsView(store: store) { route in
                    eventsPath.append(route)
                }
                .navigationTitle("Activity")
                .toolbar { globalToolbarItems }
                .navigationDestination(for: RepoRoute.self) { route in
                    RepoRouteDestinationView(store: store, route: route) { next in
                        eventsPath.append(next)
                    }
                }
            }
            .tabItem {
                Label("Activity", systemImage: "waveform.path.ecg")
            }
            .tag(PhoneTab.events)

            if store.capabilities.supportsBrowse {
                NavigationStack(path: $searchPath) {
                    SearchView(store: store, repo: nil) { route in
                        searchPath.append(route)
                    }
                    .toolbar { globalToolbarItems }
                    .navigationDestination(for: RepoRoute.self) { route in
                        RepoRouteDestinationView(store: store, route: route) { next in
                            searchPath.append(next)
                        }
                    }
                }
                .tabItem {
                    Label("Search", systemImage: "magnifyingglass")
                }
                .tag(PhoneTab.search)
            }
        }
        .shrinkingTabBar()
    }

    // MARK: - iPad / Mac Shell (Regular)

    private var padSplitShell: some View {
        NavigationSplitView {
            List(selection: $padSidebarSelection) {
                Section("Forge") {
                    Label("Activity", systemImage: "waveform.path.ecg")
                        .tag(PadSidebarItem.events)
                    if store.capabilities.supportsBrowse {
                        Label("Search", systemImage: "magnifyingglass")
                            .tag(PadSidebarItem.search)
                    }
                }

                Section("Repositories") {
                    if store.isLoadingRepos && store.repos.isEmpty {
                        ProgressView().controlSize(.small)
                    } else if store.sortedRepos.isEmpty {
                        Text("no repos")
                            .font(.system(size: 12))
                            .foregroundStyle(palette.mute)
                    } else {
                        if store.reposAreSaved { SavedListNote() }
                        ForEach(store.sortedRepos, id: \.name) { repo in
                            let selected = padSidebarSelection == .repo(repo.name)
                            HStack(spacing: 6) {
                                Text(repo.name)
                                    .font(.subheadline.weight(.medium))
                                    .lineLimit(2)
                                Spacer(minLength: 2)
                                if repo.openPrs > 0, !store.reposAreSaved {
                                    Label("\(repo.openPrs)", systemImage: "arrow.triangle.pull")
                                        .accessibilityLabel("\(repo.openPrs) open pull requests")
                                        .foregroundStyle(selected ? .white : palette.open)
                                }
                                if repo.openIssues > 0, !store.reposAreSaved {
                                    Label("\(repo.openIssues)", systemImage: "circle.dotted")
                                        .accessibilityLabel("\(repo.openIssues) open issues")
                                        .foregroundStyle(selected ? .white : palette.mute)
                                }
                            }
                            .labelStyle(.titleAndIcon)
                            .font(.caption.monospacedDigit())
                            .tag(PadSidebarItem.repo(repo.name))
                        }
                    }
                }
            }
            .tint(AnvilPalette.cleanLight.link)
            .navigationTitle("Repos")
            .toolbar { globalToolbarItems }
            .refreshable {
                await store.refreshLists()
            }
            .onChange(of: padSidebarSelection) { _, selection in
                padDetailPath = NavigationPath()
                if case let .repo(name) = selection {
                    store.selectedRepoName = name
                } else {
                    store.selectedRepoName = nil
                }
            }
        } detail: {
            NavigationStack(path: $padDetailPath) {
                Group {
                    switch padSidebarSelection {
                    case .events, nil:
                        EventsView(store: store) { route in
                            padDetailPath.append(route)
                        }
                        .navigationTitle("Activity")
                    case .search:
                        SearchView(store: store, repo: nil) { route in
                            padDetailPath.append(route)
                        }
                    case let .repo(name):
                        RepoDetailView(store: store, repo: name) { route in
                            padDetailPath.append(route)
                        }
                    }
                }
                .navigationDestination(for: RepoRoute.self) { route in
                    RepoRouteDestinationView(store: store, route: route) { next in
                        padDetailPath.append(next)
                    }
                }
            }
        }
    }

    @ToolbarContentBuilder
    private var globalToolbarItems: some ToolbarContent {
        ToolbarItem(placement: .automatic) {
            LiveStatusDot(state: store.connectionState)
        }
        if store.capabilities.supportsBrowse && !useSplitView && phoneTab != .search {
            ToolbarItem(placement: .automatic) {
                Button(action: openSearch) {
                    Image(systemName: "magnifyingglass")
                }
                .accessibilityLabel("Search")
            }
        }
        ToolbarItem(placement: .automatic) {
            Button {
                showSettings = true
            } label: {
                Image(systemName: "slider.horizontal.3")
            }
            .keyboardShortcut(",", modifiers: .command)
            .accessibilityLabel("Settings")
        }
    }

    /// iPad selects the sidebar Search; iPhone opens the search sheet unless already on Search.
    private func openSearch() {
        guard store.capabilities.supportsBrowse else { return }
        if useSplitView {
            padSidebarSelection = .search
        } else if phoneTab != .search {
            showGlobalSearch = true
        }
    }

    private func pushRoute(_ route: RepoRoute) {
        if useSplitView {
            padDetailPath.append(route)
        } else {
            switch phoneTab {
            case .repos: reposPath.append(route)
            case .events: eventsPath.append(route)
            case .search: searchPath.append(route)
            }
        }
    }
}
