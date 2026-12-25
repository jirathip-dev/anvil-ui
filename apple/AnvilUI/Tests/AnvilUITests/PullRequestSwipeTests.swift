#if os(macOS)
import AnvilFFI
@testable import AnvilUI
import AppKit
import SwiftUI
import Testing

@Suite("Swipe actions of a pull request", .serialized)
@MainActor
struct PullRequestSwipeTests {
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

    private func openList() async -> NSWindow {
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        let window = hosted(PullRequestsView(store: store, repo: "demo") { [opened] in opened.routes.append($0) })
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        window.orderBack(nil)
        return window
    }

    /// The actions VoiceOver lists for the row. The system builds them from the swipe actions.
    private func actions(in window: NSWindow) -> [NSAccessibilityCustomAction] {
        let row = element(in: window, named: "#4")
        return row?.value(forKey: "accessibilityCustomActions") as? [NSAccessibilityCustomAction] ?? []
    }

    private func shows(_ names: Set<String>, in window: NSWindow) async -> Bool {
        await settle(window) { Set(actions(in: window).map(\.name)) == names }
    }

    private func run(_ name: String, in window: NSWindow) throws {
        let action = try #require(actions(in: window).first { $0.name == name })
        #expect(action.handler?() == true)
    }

    private func openMerge(in window: NSWindow) async throws -> NSWindow {
        #expect(await shows(["Files", "Merge"], in: window))
        try run("Merge", in: window)
        #expect(await settle(window) { window.sheets.first.map { element(in: $0, named: "1 check passed") != nil } == true })
        return try #require(window.sheets.first)
    }

    private func press(_ name: String, in window: NSWindow) throws {
        let button = try #require(element(in: window, named: name))
        _ = button.perform(#selector(NSAccessibilityProtocol.accessibilityPerformPress))
    }

    @Test("VoiceOver lists the same actions, and Files opens the changed files", .timeLimit(.minutes(1)))
    func files() async throws {
        let window = await openList()
        defer { window.close() }
        #expect(await shows(["Files", "Merge"], in: window))
        try run("Files", in: window)
        #expect(opened.routes == [.pullRequest(repo: "demo", number: 4, initialTab: .files)])
    }

    @Test("Merge follows the answer of the core and leaves the row when it changes", .timeLimit(.minutes(1)))
    func offered() async {
        mock.offered = false
        let window = await openList()
        defer { window.close() }
        #expect(await settle(window) { mock.loads("offer") == 1 })
        #expect(await shows(["Files"], in: window))
        mock.offered = true
        mock.emitStreamUpdate(.tick)
        #expect(await shows(["Files", "Merge"], in: window))
        mock.samplePR.draft = true
        mock.offered = false
        mock.emitStreamUpdate(.tick)
        #expect(await shows(["Files"], in: window))
    }

    @Test("A slow answer about merging neither holds back the checks nor counts for newer ones", .timeLimit(.minutes(1)))
    func slowAnswer() async {
        let gate = RequestGate()
        mock.offerGate = gate
        let window = await openList()
        defer { window.close() }
        let checks = "checks:\(mock.samplePR.headSha)"
        #expect(await settle(window) { mock.loads("offer") == 1 })
        for state in ["running", "fail"] {
            mock.checkState = state
            mock.offered = false
            let known = mock.loads(checks)
            mock.emitStreamUpdate(.tick)
            #expect(await settle(window) { mock.loads(checks) > known })
        }
        #expect(mock.loads("offer") == 1)
        await gate.release()
        #expect(await settle(window) { mock.loads("offer") == 2 })
        #expect(await shows(["Files"], in: window))
    }

    @Test("Merge is not offered when the checks cannot be read", .timeLimit(.minutes(1)))
    func unreadableChecks() async {
        let window = await openList()
        defer { window.close() }
        #expect(await shows(["Files", "Merge"], in: window))
        mock.checksError = FfiError.Local(message: "connection reset")
        mock.emitStreamUpdate(.tick)
        #expect(await shows(["Files"], in: window))
    }

    @Test("Merge only opens the confirmation, which asks for the name of a protected branch", .timeLimit(.minutes(1)))
    func confirmation() async throws {
        let window = await openList()
        defer { window.close() }
        let sheet = try await openMerge(in: window)
        #expect(mock.lastMergeArgs == nil)
        #expect(element(in: sheet, named: "Merge #4 into main") != nil)
        let confirm = try #require(element(in: sheet, named: "Merge into main"))
        #expect(confirm.value(forKey: "accessibilityEnabled") as? Bool == false)
    }

    @Test("A commit pushed after the swipe stops the merge and refreshes the row", .timeLimit(.minutes(1)))
    func pushed() async throws {
        mock.samplePR.baseBranch = "staging"
        let window = await openList()
        defer { window.close() }
        let sheet = try await openMerge(in: window)
        mock.samplePR.headSha = "feedface1234567"
        mock.samplePR.title = "release: pushed again"
        try press("Merge", in: sheet)
        #expect(await settle(sheet) { element(in: sheet, named: "New commits were pushed") != nil })
        #expect(mock.lastMergeArgs == nil)
        #expect(store.haptics.pulse?.event == .failed)
        #expect(await settle(window) { element(in: window, named: "pushed again") != nil })
    }

    @Test("Confirming merges the commit that was shown", .timeLimit(.minutes(1)))
    func confirmed() async throws {
        mock.samplePR.baseBranch = "staging"
        let window = await openList()
        defer { window.close() }
        try press("Merge", in: try await openMerge(in: window))
        #expect(await settle(window) { mock.lastMergeArgs?.expectedHead == "abcdef1234567" })
        #expect(await settle(window) { store.haptics.pulse?.event == .merged })
    }
}
#endif
