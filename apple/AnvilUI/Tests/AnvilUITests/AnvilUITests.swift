import AnvilFFI
import AnvilUI
import Foundation
import Testing

@Suite("AnvilFFI Bridge")
struct AnvilFFIBridgeTests {
    @Test("Real Rust FFI helpers roundtrip cleanly from Swift 6")
    func ffiHelpersRoundtrip() {
        #expect(!ffiVersion().isEmpty)
        #expect(isProtectedMergeBase(branch: "main"))
        #expect(isProtectedMergeBase(branch: "master"))
        #expect(!isProtectedMergeBase(branch: "staging"))

        let pair = promotionPairForCompare(base: "main", head: "staging")
        #expect(pair == FfiPromotionPair(from: "staging", to: "main"))
        #expect(promotionPairForCompare(base: "staging", head: "feat/x") == nil)

        #expect(classifyCheck(state: "passed") == .ok)
        #expect(classifyCheck(state: "running") == .warn)
        #expect(classifyCheck(state: "failure") == .bad)
        #expect(classifyCheck(state: "neutral") == .other)

        #expect(parseProtectionList(text: "main, staging\nmain") == ["main", "staging"])
        #expect(parseMirrorLeakHits(message: "potential secret leak detected: .env; key.pem") == [".env", "key.pem"])
        #expect(parseMirrorLeakHits(message: "network timeout") == nil)

        let raw = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n"
        let files = parseUnifiedDiff(rawDiff: raw)
        #expect(files.count == 1)
        let hunk = files[0].hunks[0]
        #expect(buildSplitRows(hunk: hunk).count == 1)
        let addLine = hunk.lines[1]
        #expect(anchorOfDiffLine(path: "a.rs", line: addLine) == FfiLineAnchor(filePath: "a.rs", line: 1, side: .new))

        let comment = FfiIssueComment(
            id: 1, repo: "demo", number: 4, author: "ui", body: "nit",
            createdAt: 10, filePath: "a.rs", line: 1, side: "new"
        )
        let grouped = groupPrInlineComments(comments: [comment])
        #expect(grouped.count == 1)
        #expect(grouped[0].lineKey == "new:1:a.rs")
    }

    @Test("Real AnvilFfiClient rejects invalid server URLs")
    func clientRejectsBadUrl() {
        #expect(throws: FfiError.self) {
            _ = try AnvilFfiClient(baseUrl: "not-a-valid-url", actor: "ui", token: nil)
        }
    }

    @Test("Real AnvilFfiClient enforces exact protected-branch confirmation in Rust")
    func realClientRejectsUnconfirmedProtectedMergeAndPromote() async throws {
        let realClient = try AnvilFfiClient(baseUrl: "http://127.0.0.1:1", actor: "ui", token: nil)

        for (base, typed) in [("main", "wrong"), ("main", ""), ("main", "Main"), ("master", "main")] {
            do {
                _ = try await realClient.mergePr(repo: "demo", number: 4, baseBranch: base, expectedHead: "abc1234", typedConfirmation: typed)
                Issue.record("Expected mergePr(\(base), \(typed)) to fail with FfiError.InvalidInput")
            } catch FfiError.InvalidInput {
                // Expected: rejected synchronously by Rust MergeConfirmation::build before any HTTP request.
            } catch {
                Issue.record("Expected FfiError.InvalidInput, got \(error)")
            }
        }

        do {
            _ = try await realClient.promote(
                repo: "demo",
                baseBranch: "main",
                headBranch: "staging",
                typedConfirmation: "wrong",
                listener: nil
            )
            Issue.record("Expected promote to fail with FfiError.InvalidInput")
        } catch FfiError.InvalidInput {
            // Expected: rejected by Rust MergeConfirmation::build before compare/open/merge.
        } catch {
            Issue.record("Expected FfiError.InvalidInput, got \(error)")
        }
    }
}

@MainActor
private func waitUntil(
    timeout: Duration = .seconds(2),
    condition: @MainActor () -> Bool
) async -> Bool {
    let deadline = ContinuousClock.now + timeout
    while !condition() {
        if ContinuousClock.now >= deadline {
            return false
        }
        await Task.yield()
    }
    return true
}

@Suite("AnvilAppStore")
@MainActor
struct AnvilStoreTests {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "anvil.tests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @Test("Connects, loads capabilities/repos/events, reacts to SSE ticks, and cancels subscriptions on disconnect")
    func lifecycleAndLiveStream() async {
        let mock = MockAnvilClient()
        let secrets = InMemorySecretStore(token: "secret-123")
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: secrets,
            clientFactory: { _, _, _ in mock }
        )

        await store.connect()
        #expect(store.hasToken)
        #expect(store.capabilities.supportsBrowse)
        #expect(store.capabilities.supportsStats)
        #expect(store.capabilities.supportsProtection)
        #expect(store.repos.count == 1)
        #expect(store.events.count == 1)
        #expect(store.serverVersion == "0.4.0")
        #expect(await waitUntil { store.connectionState == .live })

        let beforeToken = store.liveRefreshToken
        mock.emitStreamUpdate(.tick)
        #expect(await waitUntil { store.liveRefreshToken > beforeToken })

        store.disconnect()
        #expect(store.connectionState == .off)
        #expect(mock.stateSubscription?.isCancelled == true)
        #expect(mock.streamSubscription?.isCancelled == true)
    }

    @Test("Merge and promote forward arguments cleanly and report all progress steps")
    func mergeAndPromoteFlows() async throws {
        let mock = MockAnvilClient()
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )
        await store.connect(startLiveStream: false)

        let beforeMerge = store.liveRefreshToken
        let merged = try await store.mergePullRequest(repo: "demo", number: 4, baseBranch: "main", expectedHead: "abcdef1234567", typedConfirmation: "main")
        #expect(merged.state == "merged")
        #expect(merged.mergeSha == "deadbeef")
        #expect(mock.lastMergeArgs?.repo == "demo")
        #expect(mock.lastMergeArgs?.number == 4)
        #expect(mock.lastMergeArgs?.baseBranch == "main")
        #expect(mock.lastMergeArgs?.expectedHead == "abcdef1234567")
        #expect(mock.lastMergeArgs?.typedConfirmation == "main")
        #expect(store.liveRefreshToken > beforeMerge)

        var seenSteps: [FfiPromotionStep] = []
        let promoted = try await store.promote(
            repo: "demo",
            baseBranch: "main",
            headBranch: "staging",
            typedConfirmation: "main"
        ) { step in
            seenSteps.append(step)
        }
        #expect(promoted.state == "merged")
        #expect(mock.lastPromoteArgs?.baseBranch == "main")
        #expect(mock.lastPromoteArgs?.headBranch == "staging")
        #expect(mock.lastPromoteArgs?.typedConfirmation == "main")
        #expect(await waitUntil { seenSteps.count == 3 })
        #expect(seenSteps == [.find, .merge(prNumber: 4), .done(prNumber: 4, mergeSha: "deadbeef")])
    }

    @Test("A push after the merge sheet opened stops the merge until the new commits are loaded")
    func pushAfterOpeningTheMergeSheetStopsIt() async throws {
        let mock = MockAnvilClient()
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )
        await store.connect(startLiveStream: false)
        let opened = MergeTarget(pr: mock.samplePR, runs: [])
        mock.samplePR.headSha = "feedface1234567"

        let refresh = store.liveRefreshToken
        let refused = await store.merge(opened, typedConfirmation: "main")
        #expect(refused == .headMoved("New commits were pushed"))
        #expect(mock.lastMergeArgs == nil)
        #expect(store.liveRefreshToken == refresh)

        let reloaded = MergeTarget(pr: mock.samplePR, runs: [])
        #expect(reloaded.id != opened.id)
        guard case let .merged(pr) = await store.merge(reloaded, typedConfirmation: "main") else {
            Issue.record("Expected the reloaded head to merge")
            return
        }
        #expect(pr.state == "merged")
        #expect(mock.lastMergeArgs?.expectedHead == "feedface1234567")
    }

    @Test("Saving a corrected token or actor restarts a dead stream on the same server URL")
    func streamEndRecoversOnTokenOrActorUpdate() async {
        let mock = MockAnvilClient()
        let secrets = InMemorySecretStore(token: nil)
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: secrets,
            clientFactory: { _, _, _ in mock }
        )

        await store.connect()
        #expect(mock.startStreamCallCount == 1)
        #expect(await waitUntil { store.connectionState == .live })

        // Simulate a terminal 401 stopping the Rust SSE loop (state transitions to off, then onEnd fires).
        mock.emitConnectionState(.off)
        mock.emitStreamEnd(FfiError.Http(status: 401, message: "missing bearer token"))
        #expect(await waitUntil { store.connectionState == .offline && store.lastError != nil })

        // A delayed state snapshot carrying `.off` or `.live` must not overwrite `.offline`.
        mock.emitSnapshot(revision: 50, connection: .off)
        #expect(await waitUntil { store.snapshotRevision == 50 })
        #expect(store.connectionState == .offline)

        // Saving a corrected token with the same URL must update the token, clear the error, and restart the stream.
        await store.updatePreferences({ _ in }, tokenUpdate: .some("valid-token"))
        #expect(mock.currentToken == "valid-token")
        #expect(store.hasToken)
        #expect(mock.startStreamCallCount == 2)
        #expect(await waitUntil { store.connectionState == .live })
        #expect(store.lastError == nil)

        let beforeTick = store.liveRefreshToken
        mock.emitStreamUpdate(.tick)
        #expect(await waitUntil { store.liveRefreshToken > beforeTick })

        // Changing actor with the same URL also restarts the stream cleanly.
        let secondSub = mock.streamSubscription
        await store.updatePreferences({ $0.actor = "bob" })
        #expect(mock.actor() == "bob")
        #expect(secondSub?.isCancelled == true)
        #expect(mock.startStreamCallCount == 3)
        #expect(await waitUntil { store.connectionState == .live })

        // Visual-only preference changes do not unnecessarily restart the live stream.
        await store.updatePreferences({ $0.scheme = .paper })
        #expect(mock.startStreamCallCount == 3)
    }

    @Test("Returning to the foreground restarts an offline stream and ignores redundant active events while live")
    func foregroundReturnRestartsOfflineStream() async {
        let mock = MockAnvilClient()
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )

        await store.connect()
        #expect(mock.startStreamCallCount == 1)
        #expect(await waitUntil { store.connectionState == .live })

        // Already live: foreground notification is a no-op.
        let restartedWhileLive = await store.handleSceneActive()
        #expect(!restartedWhileLive)
        #expect(mock.startStreamCallCount == 1)

        // Stream dies with terminal error -> offline.
        mock.emitStreamEnd(FfiError.Http(status: 401, message: "unauthorized"))
        #expect(await waitUntil { store.connectionState == .offline })

        // Returning to foreground restarts the stream even from `.offline`.
        let restartedFromOffline = await store.handleSceneActive()
        #expect(restartedFromOffline)
        #expect(mock.startStreamCallCount == 2)
        #expect(await waitUntil { store.connectionState == .live })
    }

    @Test("Pausing for background owns paused state against in-flight snapshots and restarts cleanly on foreground")
    func pauseIgnoresInFlightSnapshotsAndResumesOnForeground() async {
        let mock = MockAnvilClient()
        let store = AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: InMemorySecretStore(),
            clientFactory: { _, _, _ in mock }
        )

        await store.connect()
        #expect(mock.startStreamCallCount == 1)
        #expect(await waitUntil { store.connectionState == .live })

        let firstStreamSub = mock.streamSubscription
        store.pauseLiveStream()
        #expect(store.isLiveStreamPaused)
        #expect(store.connectionState == .off)
        #expect(firstStreamSub?.isCancelled == true)

        // An in-flight REST request completes while paused and Rust emits a snapshot still carrying `.live`.
        mock.emitSnapshot(revision: 42, connection: .live)
        #expect(await waitUntil { store.snapshotRevision == 42 })
        #expect(store.connectionState == .off)
        #expect(store.isLiveStreamPaused)

        // Any queued callback from the cancelled stream listener is also ignored.
        mock.emitConnectionState(.live)
        mock.emitSnapshot(revision: 43, connection: .live)
        #expect(await waitUntil { store.snapshotRevision == 43 })
        #expect(store.connectionState == .off)

        // Returning to foreground sees the paused state and restarts the stream.
        let restarted = await store.handleSceneActive()
        #expect(restarted)
        #expect(!store.isLiveStreamPaused)
        #expect(mock.startStreamCallCount == 2)
        #expect(await waitUntil { store.connectionState == .live })

        let beforeTick = store.liveRefreshToken
        mock.emitStreamUpdate(.tick)
        #expect(await waitUntil { store.liveRefreshToken > beforeTick })
    }

    private func makeStore(old: MockAnvilClient, new: MockAnvilClient) -> AnvilAppStore {
        AnvilAppStore(
            defaults: makeIsolatedDefaults(),
            secretStore: InMemorySecretStore(),
            clientFactory: { url, _, _ in url == "http://new:4100" ? new : old }
        )
    }

    private func waitForRequests(_ count: Int, at gate: RequestGate) async -> Bool {
        let deadline = ContinuousClock.now + .seconds(2)
        while await gate.waiting < count {
            if ContinuousClock.now >= deadline { return false }
            await Task.yield()
        }
        return true
    }

    @Test("A refresh of the old server never overwrites the new server after a URL change", arguments: [true, false])
    func urlChangeDuringRefreshKeepsNewServerState(oldServerIsDead: Bool) async {
        let gate = RequestGate()
        let old = MockAnvilClient()
        old.gate = gate
        old.version = "0.1.0"
        old.caps = FfiCapabilities(features: [], source: .probed, supportsBrowse: false, supportsProtection: false, supportsStats: false)
        old.repos = []
        old.events = []
        old.listReposError = oldServerIsDead ? FfiError.Local(message: "connect timed out") : nil
        let new = MockAnvilClient()
        let store = makeStore(old: old, new: new)

        let staleConnect = Task { await store.connect(startLiveStream: false) }
        #expect(await waitForRequests(4, at: gate))
        #expect(store.isLoadingRepos)

        await store.updatePreferences({ $0.serverURL = "http://new:4100" })
        #expect(store.capabilities.supportsBrowse)

        await gate.release()
        await staleConnect.value
        #expect(store.capabilities == new.caps)
        #expect(store.repos == new.repos)
        #expect(store.events == new.events)
        #expect(store.serverVersion == "0.4.0")
        #expect(store.lastError == nil)
        #expect(!store.isLoadingRepos)
        #expect(!store.isLoadingEvents)
    }

    @Test("Stats that arrive from the old server after a URL change are not cached")
    func urlChangeDropsLateStats() async throws {
        let old = MockAnvilClient()
        let store = makeStore(old: old, new: MockAnvilClient())
        await store.connect(startLiveStream: false)
        let gate = RequestGate()
        old.gate = gate

        let strip = Task { await store.loadStatsStripIfNeeded(repo: "demo") }
        let screen = Task { try await store.getStats(repo: "demo", gitRef: nil) }
        #expect(await waitForRequests(2, at: gate))
        await store.updatePreferences({ $0.serverURL = "http://new:4100" })

        await gate.release()
        await strip.value
        _ = try await screen.value
        #expect(store.repoStatsStrip.isEmpty)
    }

    @Test("Disconnecting during a refresh clears the loading flags")
    func disconnectDuringRefreshStopsLoading() async {
        let gate = RequestGate()
        let mock = MockAnvilClient()
        mock.gate = gate
        let store = makeStore(old: mock, new: mock)

        let refresh = Task { await store.connect(startLiveStream: false) }
        #expect(await waitForRequests(4, at: gate))
        store.disconnect()
        #expect(!store.isLoadingRepos)
        #expect(!store.isLoadingEvents)

        await gate.release()
        await refresh.value
        #expect(store.serverVersion == nil)
    }

    @Test("Preferences update actor/token in place, drafts survive ticks, and capabilities gate visible sections")
    func prefsDraftsAndSections() async {
        let mock = MockAnvilClient()
        let secrets = InMemorySecretStore()
        let defaults = makeIsolatedDefaults()
        let store = AnvilAppStore(
            defaults: defaults,
            secretStore: secrets,
            clientFactory: { _, _, _ in mock }
        )
        await store.connect()
        #expect(await waitUntil { store.connectionState == .live })

        await store.updatePreferences({ $0.actor = "alice"; $0.scheme = .paper }, tokenUpdate: .some("tok-1"))
        #expect(mock.actor() == "alice")
        #expect(mock.currentToken == "tok-1")
        #expect(store.hasToken)
        #expect(AnvilPreferences.load(from: defaults).scheme == .cleanLight)
        #expect(await waitUntil { store.connectionState == .live })

        store.setDraft("half typed comment", for: "c:demo#1")
        let beforeTick = store.liveRefreshToken
        mock.emitStreamUpdate(.tick)
        #expect(await waitUntil { store.liveRefreshToken > beforeTick })
        #expect(store.draft(for: "c:demo#1") == "half typed comment")
        store.clearDraft(for: "c:demo#1")
        #expect(store.draft(for: "c:demo#1").isEmpty)

        let minimalCaps = FfiCapabilities(features: [], source: .probed, supportsBrowse: false, supportsProtection: false, supportsStats: false)
        #expect(RepoSection.visible(for: minimalCaps) == [.pulls, .issues, .branches, .settings])
        #expect(RepoSection.visible(for: mock.caps) == [.code, .pulls, .issues, .commits, .branches, .stats, .settings])
    }
}

@Suite("AnvilFormatter & Schemes")
struct AnvilFormatterTests {
    @Test("Relative time, byte sizes, percentages, search highlights, and event descriptions")
    func formattingAndEvents() {
        let now: Int64 = 1_700_000_000
        #expect(AnvilFormatter.ago(now - 10, now: now) == "now")
        #expect(AnvilFormatter.ago(now - 120, now: now) == "2m")
        #expect(AnvilFormatter.ago(now - 7200, now: now) == "2h")
        #expect(AnvilFormatter.ago(now - 86400 * 3, now: now) == "3d")
        #expect(AnvilFormatter.shortSha("abcdef123456") == "abcdef1")
        #expect(AnvilFormatter.byteSize(512) == "512 B")
        #expect(AnvilFormatter.byteSize(2048) == "2.0 KB")
        #expect(AnvilFormatter.percent(0.05) == "<0.1%")
        #expect(AnvilFormatter.percent(3.2) == "3.2%")
        #expect(AnvilFormatter.percent(62.4) == "62%")
        #expect(AnvilFormatter.utcDay(1_700_000_000) == "2023-11-14")

        let hits = AnvilFormatter.highlightSegments(text: "Hello Anvil World", query: "anvil")
        #expect(hits.count == 3)
        #expect(hits[1].part == "Anvil" && hits[1].isHit)

        let ev = FfiForgeEvent(
            seq: 1, ts: now, repo: "demo", kind: "issue.opened", actor: "alice",
            dataJson: #"{"number":7,"title":"Fix diff"}"#
        )
        let desc = AnvilFormatter.describeEvent(ev)
        #expect(desc.detail == "#7 Fix diff")
        #expect(desc.sha == nil)
        #expect(desc.target == .issue(repo: "demo", number: 7))

        let sync = AnvilFormatter.describeEvent(FfiForgeEvent(
            seq: 2, ts: now, repo: "demo", kind: "pr.synchronize", actor: "bot",
            dataJson: #"{"number":7,"sha":"abcdef0123456789"}"#
        ))
        #expect(sync.detail == "#7")
        #expect(sync.sha == "abcdef0")
        let check = AnvilFormatter.describeEvent(FfiForgeEvent(
            seq: 3, ts: now, repo: "demo", kind: "check.updated", actor: "ci",
            dataJson: #"{"name":"build","state":"success","sha":"fedcba9876"}"#
        ))
        #expect(check.detail == "build success")
        #expect(check.sha == "fedcba9")

        #expect(AnvilSchemeChoice.auto.next() == .cleanLight)
        #expect(AnvilSchemeChoice.cleanLight.next() == .cleanDark)
        #expect(AnvilSchemeChoice.cleanDark.next() == .auto)
        #expect(AnvilSchemeChoice.paper.next() == .cleanDark)
        #expect(AnvilSchemeChoice.githubDark.next() == .auto)
        #expect(AnvilSchemeChoice.githubDark.appearance == .cleanDark)
        #expect(AnvilSchemeChoice.paper.appearance == .cleanLight)
        #expect(AnvilSchemeChoice.auto.displayName == "System")
        #expect(AnvilSchemeChoice.cleanLight.displayName == "Light")
        #expect(AnvilSchemeChoice.cleanDark.displayName == "Dark")
        #expect(AnvilSchemeChoice.paper.displayName == "Light")
        #expect(AnvilSchemeChoice.githubDark.displayName == "Dark")
        #expect(AnvilPalette.resolve(.auto, system: .dark) == .cleanDark)
        #expect(AnvilPalette.resolve(.auto, system: .light) == .cleanLight)
        #expect(AnvilPalette.resolve(.githubDark, system: .light) == .githubDark)
        #expect(AnvilPalette.resolve(.paper, system: .dark) == .paper)
    }
}
