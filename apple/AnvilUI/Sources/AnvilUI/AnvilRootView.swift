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
        TabView(selection: $phoneTab) {
            NavigationStack(path: $reposPath) {
                ReposView(store: store) { repoName in
                    reposPath.append(repoName)
                }
                .navigationTitle("Anvil")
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
                Label("Activity", systemImage: "bolt.horizontal")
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
    }

    // MARK: - iPad / Mac Shell (Regular)

    private var padSplitShell: some View {
        NavigationSplitView {
            List(selection: $padSidebarSelection) {
                Section("Forge") {
                    Label("Activity", systemImage: "bolt.horizontal")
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
                        ForEach(store.sortedRepos, id: \.name) { repo in
                            HStack(spacing: 6) {
                                Text(repo.name)
                                    .anvilMono(13, weight: .semibold)
                                    .lineLimit(1)
                                Spacer()
                                if repo.openPrs > 0 {
                                    Text("\(repo.openPrs)p")
                                        .anvilMono(10, weight: .bold)
                                        .foregroundStyle(palette.green)
                                }
                                if repo.openIssues > 0 {
                                    Text("\(repo.openIssues)i")
                                        .anvilMono(10, weight: .bold)
                                        .foregroundStyle(palette.amber)
                                }
                            }
                            .tag(PadSidebarItem.repo(repo.name))
                        }
                    }
                }
            }
            .navigationTitle("Anvil")
            .toolbar { globalToolbarItems }
            .refreshable {
                await store.refreshTopLevel()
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
        if store.capabilities.supportsBrowse && (useSplitView ? padSidebarSelection != .search : phoneTab != .search) {
            ToolbarItem(placement: .automatic) {
                Button {
                    showGlobalSearch = true
                } label: {
                    Image(systemName: "magnifyingglass")
                }
                .keyboardShortcut("k", modifiers: .command)
                .accessibilityLabel("Search")
            }
        }
        ToolbarItem(placement: .automatic) {
            Button {
                showSettings = true
            } label: {
                Image(systemName: "gearshape")
            }
            .keyboardShortcut(",", modifiers: .command)
            .accessibilityLabel("Settings")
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
