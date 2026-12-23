#if os(macOS)
import AnvilFFI
import AnvilUI
import AppKit
import SwiftUI
import Testing

/// Every screen that waits for a server feature before it loads.
enum GatedScreen: String, CaseIterable, Sendable {
    case tree, blob, commits, commit, branches, compare, stats, search, protection

    @MainActor
    func view(store: AnvilAppStore) -> AnyView {
        switch self {
        case .tree: AnyView(CodeTreeView(store: store, repo: "demo", refAndPath: "staging", onNavigate: { _ in }))
        case .blob: AnyView(CodeBlobView(store: store, repo: "demo", refAndPath: "staging/README.md", onNavigate: { _ in }))
        case .commits: AnyView(CommitsLogView(store: store, repo: "demo", onNavigate: { _ in }))
        case .commit: AnyView(CommitDetailView(store: store, repo: "demo", sha: "abcdef1", onNavigate: { _ in }))
        case .branches: AnyView(BranchesView(store: store, repo: "demo", onNavigate: { _ in }))
        case .compare: AnyView(CompareView(store: store, repo: "demo", base: "main", head: "staging", onNavigate: { _ in }))
        case .stats: AnyView(StatsView(store: store, repo: "demo", onNavigate: { _ in }))
        case .search: AnyView(SearchView(store: store, repo: "demo", initialQuery: "anvil", onNavigate: { _ in }))
        case .protection: AnyView(RepoSettingsView(store: store, repo: "demo"))
        }
    }
}

@Suite("Support that arrives while a screen is open", .serialized)
@MainActor
struct LateSupportTests {
    private let mock = MockAnvilClient()
    private let store: AnvilAppStore
    private let known: FfiCapabilities

    init() {
        let mock = mock
        known = mock.caps
        mock.caps = FfiCapabilities(features: [], source: .probed, supportsBrowse: false, supportsProtection: false, supportsStats: false)
        store = AnvilAppStore(
            defaults: UserDefaults(suiteName: "anvil.tests.\(UUID().uuidString)")!,
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )
    }

    /// Opens the screen and returns once its first load attempt has run.
    private func open(_ screen: GatedScreen) async -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 900),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        var opened = false
        window.contentView = NSHostingView(rootView: screen.view(store: store).task { opened = true })
        #expect(await settle(window) { opened })
        await drain(window)
        return window
    }

    private func settle(_ window: NSWindow, until condition: () -> Bool) async -> Bool {
        let deadline = ContinuousClock.now + .seconds(10)
        while !condition() {
            if ContinuousClock.now >= deadline { return false }
            window.layoutIfNeeded()
            await Task.yield()
        }
        return true
    }

    /// Lets work that is already queued on the main actor finish.
    private func drain(_ window: NSWindow) async {
        for _ in 0..<100 {
            window.layoutIfNeeded()
            await Task.yield()
        }
    }

    private func fields(in window: NSWindow) -> [String] {
        func walk(_ view: NSView) -> [String] {
            ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(walk)
        }
        return window.contentView.map(walk) ?? []
    }

    private func supportArrives() {
        mock.caps = known
        mock.emitSnapshot(revision: 2, connection: .live)
    }

    @Test("Each gated screen loads once support is known, without a stream tick", arguments: GatedScreen.allCases)
    func loadsWhenSupportArrives(screen: GatedScreen) async {
        await store.connect(startLiveStream: false)
        let window = await open(screen)
        defer { window.close() }
        #expect(mock.loads(screen.rawValue) == 0)

        supportArrives()
        #expect(await settle(window) { mock.loads(screen.rawValue) == 1 })
        await drain(window)
        #expect(mock.loads(screen.rawValue) == 1)
        #expect(store.liveRefreshToken == 0)
    }

    @Test("Protection settings appear only with the server's values")
    func protectionFormShowsLoadedValues() async {
        await store.connect(startLiveStream: false)
        let window = await open(.protection)
        defer { window.close() }
        let mirrorOnly = fields(in: window)
        #expect(mirrorOnly.count == 2)

        supportArrives()
        #expect(await settle(window) { fields(in: window).count == 4 })
        #expect(fields(in: window).contains("ci"))
    }

    @Test("A failed protection load leaves no form to save")
    func failedProtectionLoadHidesForm() async {
        mock.protectionError = FfiError.Local(message: "connection reset")
        await store.connect(startLiveStream: false)
        let window = await open(.protection)
        defer { window.close() }

        supportArrives()
        #expect(await settle(window) { mock.loads("protection") == 1 })
        await drain(window)
        #expect(fields(in: window).count == 2)
    }
}
#endif
