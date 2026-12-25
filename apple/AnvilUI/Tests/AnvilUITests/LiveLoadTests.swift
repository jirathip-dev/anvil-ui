import AnvilFFI
@testable import AnvilUI
import Foundation
import Testing

#if os(macOS)
import AppKit
import SwiftUI
#endif

@Suite("Lists at once, grouped ticks and code that stays", .serialized)
@MainActor
struct LiveLoadTests {
    private let defaults = UserDefaults(suiteName: "anvil.tests.\(UUID().uuidString)")!

    private func store(_ client: any AnvilFfiClientProtocol) -> AnvilAppStore {
        AnvilAppStore(defaults: defaults, secretStore: InMemorySecretStore(), clientFactory: { _, _, _ in client })
    }

    @Test("Repos and events show while the capability check never answers", .timeLimit(.minutes(1)))
    func hungSupportCheck() async {
        let gate = RequestGate()
        let mock = MockAnvilClient()
        mock.supportGate = gate
        mock.snapshotsAreSilent = true
        let store = store(mock)
        let connect = Task { await store.connect(startLiveStream: false) }
        #expect(await waitUntil { !store.repos.isEmpty && !store.events.isEmpty && !store.isLoadingRepos })
        #expect(!store.capabilities.supportsBrowse)
        await store.refreshLists()
        #expect(mock.loads("repos") == 2)
        await gate.release()
        await connect.value
        #expect(store.capabilities.supportsBrowse)
    }

    @Test("Fifty ticks share a few refreshes, and those finish", .timeLimit(.minutes(1)))
    func groupedTicks() async {
        let mock = MockAnvilClient()
        let store = store(mock)
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        let before = (repos: mock.loads("repos"), events: mock.loads("events"), token: store.liveRefreshToken)
        let gate = RequestGate()
        mock.gate = gate
        mock.repos = []
        for _ in 0..<25 { mock.emitStreamUpdate(.tick) }
        #expect(await waitUntil { mock.loads("repos") > before.repos && mock.loads("events") > before.events })
        for _ in 0..<25 { mock.emitStreamUpdate(.tick) }
        mock.emitConnectionState(.reconnecting)
        #expect(await waitUntil { store.connectionState == .reconnecting })
        #expect(mock.loads("repos") == before.repos + 1)
        await gate.release()
        await store.streamRefreshTask?.value
        #expect(store.repos.isEmpty)
        #expect(mock.loads("repos") == before.repos + 2)
        #expect(mock.loads("events") == before.events + 2)
        #expect(store.liveRefreshToken == before.token + 2)
    }

    @Test("The last known list shows until fresh data, and never for another server", .timeLimit(.minutes(1)))
    func savedList() async {
        let saved = #"{"server":"http://127.0.0.1:9","repos":[{"name":"kept","path":"/kept.git","default_branch":"main"}],"#
            + #""activity":{"kept":7},"support":{"features":["browse"],"listed":true}}"#
        let store = AnvilAppStore(defaults: defaults, secretStore: InMemorySecretStore())
        await store.updatePreferences { $0.serverURL = "http://127.0.0.1:9" }
        defaults.set(saved, forKey: "anvil.saved")
        await store.connect(startLiveStream: false)
        #expect(store.repos.map(\.name) == ["kept"])
        #expect(store.reposAreSaved)
        #expect(store.lastActivityByRepo == ["kept": 7])
        #expect(store.capabilities.supportsBrowse)
        #expect(store.lastError != nil)

        await store.updatePreferences { $0.serverURL = "http://127.0.0.1:10" }
        #expect(store.repos.isEmpty)
        #expect(!store.reposAreSaved)
        #expect(!store.capabilities.supportsBrowse)
        #expect(defaults.string(forKey: "anvil.saved")?.contains("kept") != true)

        defaults.set(saved, forKey: "anvil.saved")
        await store.connect(startLiveStream: false)
        #expect(store.repos.isEmpty)
    }

    #if os(macOS)
    @Test("An open code screen reloads only when its branch moved", .timeLimit(.minutes(1)),
          arguments: [GatedScreen.tree, .blob, .commits, .compare, .stats])
    func codeStays(screen: GatedScreen) async {
        let mock = MockAnvilClient()
        let store = store(mock)
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 900), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: screen.view(store: store))
        defer { window.close() }
        #expect(await settle(window) { mock.loads(screen.rawValue) == 1 })

        for refresh in 1...2 {
            let checked = mock.loads("moved")
            mock.emitStreamUpdate(.tick)
            #expect(await settle(window) { mock.loads("moved") > checked }, "\(refresh)")
        }
        #expect(mock.loads(screen.rawValue) == 1)

        mock.movedRefs = ["demo/staging"]
        mock.emitStreamUpdate(.tick)
        #expect(await settle(window) { mock.loads(screen.rawValue) == 2 })

        mock.unansweredChecks = 3
        mock.emitStreamUpdate(.tick)
        #expect(await settle(window) { mock.loads(screen.rawValue) == 3 }, "one tick must be enough after an outage")
        #expect(mock.loads("pause") >= 2)
    }

    @Test("A changed default branch replaces the one that was known, even when its reply is late", .timeLimit(.minutes(1)))
    func changedDefault() async {
        let mock = MockAnvilClient()
        let gate = RequestGate()
        mock.slowCommits = ("staging", gate)
        let store = store(mock)
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        await store.loadStatsStripIfNeeded(repo: "demo")
        #expect(store.repoStatsStrip["demo"]?.gitRef == "staging")
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 900), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: GatedScreen.commits.view(store: store))
        defer { window.close() }
        #expect(await settle(window) { mock.loads("commits") == 1 })

        mock.repos = mock.repos.map { repo in
            var repo = repo
            repo.defaultBranch = "main"
            return repo
        }
        await store.refreshLists()
        #expect(await settle(window) { mock.loads("commits") == 2 })
        await gate.release()
        await store.loadStatsStripIfNeeded(repo: "demo")
        #expect(store.repoStatsStrip["demo"]?.gitRef == "main")
        mock.emitStreamUpdate(.tick)
        #expect(await settle(window) { !mock.checkedRefs.isEmpty })
        #expect(Set(mock.checkedRefs) == ["main"])
    }

    @Test("A late reply for one commit page never replaces a newer page", .timeLimit(.minutes(1)))
    func latePage() async throws {
        let mock = MockAnvilClient()
        let gate = RequestGate()
        mock.slowPage = (50, gate)
        let store = store(mock)
        await store.connect(startLiveStream: false)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 900), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: GatedScreen.commits.view(store: store))
        NSApplication.shared.accessibilitySetValue(true, forAttribute: .init(rawValue: "AXEnhancedUserInterface"))
        defer { window.close() }
        #expect(await settle(window) { element(in: window, named: "from 0") != nil })

        for page in 2...3 {
            let older = try #require(element(in: window, named: "Older"))
            _ = older.perform(#selector(NSAccessibilityProtocol.accessibilityPerformPress))
            #expect(await settle(window) { mock.loads("commits") == page })
        }
        #expect(await settle(window) { element(in: window, named: "from 100") != nil })
        await gate.release()
        for _ in 0..<200 {
            window.layoutIfNeeded()
            await Task.yield()
        }
        #expect(element(in: window, named: "from 50") == nil)
        #expect(element(in: window, named: "from 100") != nil)
    }

    private func element(in window: NSWindow, named name: String) -> NSObject? {
        var open: [NSObject] = window.contentView.map { [$0] } ?? []
        while let node = open.popLast() {
            let texts = ["accessibilityLabel", "accessibilityTitle", "accessibilityValue"]
                .filter { node.responds(to: Selector($0)) }
                .compactMap { node.value(forKey: $0) }
            if texts.contains(where: { "\($0)".contains(name) }) { return node }
            guard node.responds(to: Selector(("accessibilityChildren"))) else { continue }
            open += node.value(forKey: "accessibilityChildren") as? [NSObject] ?? []
        }
        return nil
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
    #endif
}
