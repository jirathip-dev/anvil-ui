import AnvilFFI
import AnvilUI
import SwiftUI
import Testing

@Suite("Haptics")
@MainActor
struct HapticsTests {
    private let mock = MockAnvilClient()
    private let store: AnvilAppStore

    init() {
        let mock = mock
        store = AnvilAppStore(
            defaults: UserDefaults(suiteName: "anvil.tests.\(UUID().uuidString)")!,
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )
    }

    private var played: Haptics.Pulse? { store.haptics.pulse }

    private func target(head: String) -> MergeTarget {
        var pr = mock.samplePR
        pr.headSha = head
        return MergeTarget(pr: pr, checks: .unavailable)
    }

    @Test("Each event maps to its feedback", arguments: HapticEvent.allCases)
    func mapping(event: HapticEvent) {
        let expected: SensoryFeedback = switch event {
        case .merged, .commented, .created, .closedOrReopened: .success
        case .failed: .error
        case .tabChanged: .selection
        }
        #expect(event.feedback == expected)
    }

    @Test("An accepted merge gives one success, after the server answered")
    func merged() async {
        await store.connect(startLiveStream: false)
        #expect(played == nil)
        _ = await store.merge(target(head: mock.samplePR.headSha), typedConfirmation: "main")
        #expect(played?.event == .merged && played?.count == 1)
    }

    @Test("A refused merge gives one error and no success")
    func refusedMerge() async {
        await store.connect(startLiveStream: false)
        _ = await store.merge(target(head: "0000000"), typedConfirmation: "main")
        #expect(played?.event == .failed && played?.count == 1)
    }

    @Test("Nothing plays until the request finishes")
    func waitsForTheAnswer() async throws {
        let gate = RequestGate()
        let haptics = store.haptics
        let action = Task { try await haptics.action(.created) { await gate.pass() } }
        while await gate.waiting == 0 { await Task.yield() }
        #expect(played == nil)
        await gate.release()
        try await action.value
        #expect(played?.event == .created && played?.count == 1)
    }

    @Test("A comment that lands before the close fails gives only the error")
    func halfFailedAction() async {
        await store.connect(startLiveStream: false)
        await #expect(throws: FfiError.self) {
            try await store.haptics.action(.closedOrReopened) {
                _ = try await store.createIssueComment(repo: "demo", number: 1, body: "done")
                throw FfiError.Local(message: "connection reset")
            }
        }
        #expect(played?.event == .failed && played?.count == 1)
    }

    @Test("An action without a success event is silent unless it fails")
    func quietAction() async throws {
        try await store.haptics.action(nil) {}
        #expect(played == nil)
        await #expect(throws: FfiError.self) {
            try await store.haptics.action(nil) { throw FfiError.Local(message: "refused") }
        }
        #expect(played?.event == .failed && played?.count == 1)
    }

    @Test("Repeating an action is felt again")
    func repeats() {
        store.haptics.play(.tabChanged)
        let first = played
        store.haptics.play(.tabChanged)
        #expect(first != nil && played != first)
    }

    @Test("A live tick, a lost stream and a background refresh give nothing")
    func backgroundUpdates() async {
        await store.connect()
        let before = store.liveRefreshToken
        mock.emitStreamUpdate(.tick)
        #expect(await waitUntil { store.liveRefreshToken > before })
        mock.emitStreamEnd(FfiError.Local(message: "connection reset"))
        while store.connectionState != .offline { await Task.yield() }
        mock.listReposError = FfiError.Local(message: "connection reset")
        await store.refreshTopLevel()
        #expect(store.lastError != nil)
        #expect(played == nil)
    }

    @Test("Only picking another tab ticks")
    func tabs() {
        var selected = RepoSection.pulls
        let source = Binding { selected } set: { selected = $0 }
        let tab = store.haptics.tab(source)
        tab.wrappedValue = .pulls
        source.wrappedValue = .code
        #expect(selected == .code && played == nil)
        tab.wrappedValue = .issues
        #expect(selected == .issues)
        #expect(played?.event == .tabChanged && played?.count == 1)
    }
}
