#if os(macOS)
import AnvilFFI
@testable import AnvilUI
import AppKit
import SwiftUI
import Testing

@Suite("Needs a look", .serialized)
@MainActor
struct NeedsLookTests {
    @MainActor
    private final class Opened {
        var routes: [RepoRoute] = []
    }

    private let mock = MockAnvilClient()
    private let store: AnvilAppStore
    private let opened = Opened()

    init() {
        let mock = mock
        store = AnvilAppStore(
            defaults: UserDefaults(suiteName: "anvil.tests.\(UUID().uuidString)")!,
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )
    }

    private func pulls(_ count: Int) -> [FfiFailingPr] {
        (0..<count).map {
            FfiFailingPr(repo: "atlas", number: UInt64(13 + $0), title: "Keep the selected branch",
                         headBranch: "fix/ordering", baseBranch: "staging", headSha: "abc1234",
                         updatedAt: 1_700_000_000, failedChecks: 1)
        }
    }

    private func openRepos() async -> NSWindow {
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        let window = hosted(ReposView(store: store) { [opened] in opened.routes.append($0) } onSelectRepo: { _ in })
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        window.orderBack(nil)
        return window
    }

    private func shows(_ text: String, in window: NSWindow) -> Bool {
        element(in: window, named: text) != nil
    }

    private func press(_ name: String, in window: NSWindow) throws {
        let button = try #require(element(in: window, named: name))
        _ = button.perform(#selector(NSAccessibilityProtocol.accessibilityPerformPress))
    }

    @Test("The core counts every failed check and shows five rows first", arguments: [0, 1, 5, 12])
    func counts(failing: Int) {
        let look = needsLook(pulls: pulls(failing), showAll: false)
        #expect((look == nil) == (failing == 0))
        #expect(look?.rows.count ?? 0 == min(failing, 5))
        #expect((look?.showAll != nil) == (failing > 5))
        #expect(look.map { $0.summary == (failing == 1 ? "1 failed check" : "\(failing) failed checks") } ?? true)
        #expect(needsLook(pulls: pulls(failing), showAll: true)?.rows.count ?? 0 == failing)
    }

    @Test("Nothing to look at leaves nothing on screen", .timeLimit(.minutes(1)))
    func nothing() async {
        let window = await openRepos()
        defer { window.close() }
        #expect(await settle(window) { mock.loads("failing") == 1 && shows("demo", in: window) })
        #expect(!shows("Needs a look", in: window))
        #expect(!shows("failed check", in: window))
    }

    @Test("Starting asks once; a reconnect, a restart and a new connection ask again", .timeLimit(.minutes(1)))
    func startsOnce() async {
        let window = await openRepos()
        defer { window.close() }
        #expect(await settle(window) { mock.loads("failing") == 1 && shows("demo", in: window) })
        mock.emitConnectionState(.reconnecting)
        #expect(await waitUntil { store.connectionState == .reconnecting })
        #expect(store.streamRefreshTask == nil, "the first event must not load again")
        #expect(mock.loads("repos") == 1 && mock.loads("events") == 1)

        mock.emitConnectionState(.live)
        mock.emitStreamUpdate(.`init`)
        #expect(await settle(window) { mock.loads("failing") == 2 })

        store.pauseLiveStream()
        await store.handleSceneActive()
        #expect(await settle(window) { mock.loads("failing") == 3 })

        await store.connect()
        #expect(await settle(window) { mock.loads("failing") == 4 })
    }

    @Test("Show all reveals the rest, and a row opens its pull request", .timeLimit(.minutes(1)))
    func rows() async throws {
        mock.failing.pulls = pulls(12)
        let window = await openRepos()
        defer { window.close() }
        #expect(await settle(window) { shows("Needs a look", in: window) && shows("12 failed checks", in: window) })
        #expect(shows("atlas#17", in: window) && !shows("atlas#18", in: window))
        try press("atlas#13", in: window)
        #expect(opened.routes == [.pullRequest(repo: "atlas", number: 13)])
        try press("Show all", in: window)
        #expect(await settle(window) { shows("atlas#18", in: window) && !shows("Show all", in: window) })
    }

    @Test("A live update removes a pull request that passes on a new commit", .timeLimit(.minutes(1)))
    func passes() async {
        mock.failing.pulls = pulls(1)
        let window = await openRepos()
        defer { window.close() }
        #expect(await settle(window) { shows("1 failed check", in: window) })
        mock.failing.pulls = []
        mock.emitStreamUpdate(.tick)
        #expect(await settle(window) { !shows("Needs a look", in: window) && !shows("atlas#13", in: window) })
    }

    @Test("A failed load says so and offers a retry", .timeLimit(.minutes(1)))
    func failed() async throws {
        mock.failing.problem = "Failed checks could not be loaded: HTTP 500"
        let window = await openRepos()
        defer { window.close() }
        #expect(await settle(window) { shows("Failed checks could not be loaded", in: window) })
        #expect(!shows("Needs a look", in: window))
        mock.failing = FfiFailingPrs(pulls: pulls(1), problem: nil)
        try press("Retry", in: window)
        #expect(await settle(window) {
            shows("Needs a look", in: window) && !shows("could not be loaded", in: window)
        })
    }
}
#endif
