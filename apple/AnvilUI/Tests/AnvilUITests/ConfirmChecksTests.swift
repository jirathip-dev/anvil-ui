#if os(macOS)
import AnvilFFI
@testable import AnvilUI
import AppKit
import SwiftUI
import Testing

/// The sheets that ask for confirmation above the checks of one commit.
enum ConfirmSheet: String, CaseIterable, Sendable {
    case merge, promote

    var sha: String { self == .merge ? "abcdef1234567" : "abcdef1" }
}

@Suite("Checks in the confirmation sheets", .serialized)
@MainActor
struct ConfirmChecksTests {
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

    private func open(_ sheet: ConfirmSheet) async throws -> NSWindow {
        switch sheet {
        case .merge:
            let target = MergeTarget(pr: mock.samplePR, checks: .loading)
            return hosted(MergePullRequestSheet(store: store, target: target, onMerged: { _ in }, onLoadNewCommits: {}))
        case .promote:
            let compare = try await mock.compare(repo: "demo", base: "main", head: "staging", threeDot: true)
            let pair = try #require(promotionPairForCompare(base: "main", head: "staging"))
            return hosted(PromoteConfirmationSheet(store: store, repo: "demo", pair: pair, compare: compare,
                                                   existingPR: nil, onOpenPR: { _ in }, onCompleted: {}))
        }
    }

    private func shows(_ note: String, in window: NSWindow) -> Bool { element(in: window, named: note) != nil }

    @Test("A sheet opened before the checks are known waits, then shows them", .timeLimit(.minutes(1)),
          arguments: ConfirmSheet.allCases)
    func waits(sheet: ConfirmSheet) async throws {
        let gate = RequestGate()
        mock.checksGate = gate
        await store.connect(startLiveStream: false)
        let window = try await open(sheet)
        defer { window.close() }
        #expect(await settle(window) { mock.loads("checks:\(sheet.sha)") == 1 && shows("Loading checks…", in: window) })
        #expect(!shows("Checks unavailable", in: window))
        await gate.release()
        #expect(await settle(window) { shows("1 check passed", in: window) })
        #expect(!shows("Loading checks…", in: window))
    }

    @Test("Checks that cannot be read say so, and recover on the next update", .timeLimit(.minutes(1)),
          arguments: ConfirmSheet.allCases)
    func recovers(sheet: ConfirmSheet) async throws {
        mock.checksError = FfiError.Local(message: "connection reset")
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })
        let window = try await open(sheet)
        defer { window.close() }
        #expect(await settle(window) { shows("Checks unavailable", in: window) })
        mock.checksError = nil
        mock.checkState = "failed"
        mock.emitStreamUpdate(.tick)
        #expect(await settle(window) { shows("1 check failed", in: window) })
    }

    @Test("Merge pressed while the checks load opens a sheet that waits for them", .timeLimit(.minutes(1)))
    func earlyMerge() async throws {
        let gate = RequestGate()
        mock.checksGate = gate
        await store.connect(startLiveStream: false)
        let window = hosted(PullRequestDetailView(store: store, repo: "demo", number: 4, onNavigate: { _ in }))
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        window.orderBack(nil)
        defer { window.close() }
        #expect(await settle(window) { shows("Loading checks…", in: window) })
        let merge = try #require(element(in: window, named: "Merge into main…"))
        _ = merge.perform(#selector(NSAccessibilityProtocol.accessibilityPerformPress))
        #expect(await settle(window) { window.sheets.first.map { shows("Loading checks…", in: $0) } == true })
        let sheet = try #require(window.sheets.first)
        #expect(!shows("Checks unavailable", in: sheet))
        await gate.release()
        #expect(await settle(sheet) { shows("1 check passed", in: sheet) })
    }
}
#endif
