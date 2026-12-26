import AnvilFFI
import AnvilUI
import Foundation

final class FakeStreamSubscription: StreamSubscription, @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false

    init() {
        super.init(noHandle: .init())
    }

    required init(unsafeFromHandle handle: UInt64) {
        super.init(unsafeFromHandle: handle)
    }

    var isCancelled: Bool {
        lock.withLock { cancelled }
    }

    override func cancel() {
        lock.withLock { cancelled = true }
    }

    override func isFinished() -> Bool {
        isCancelled
    }
}

final class InMemorySecretStore: AnvilSecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var token: String?

    init(token: String? = nil) {
        self.token = token
    }

    func loadToken() -> String? {
        lock.withLock { token }
    }

    func saveToken(_ token: String?) {
        lock.withLock {
            let trimmed = token?.trimmingCharacters(in: .whitespacesAndNewlines)
            self.token = (trimmed?.isEmpty ?? true) ? nil : trimmed
        }
    }
}

/// Holds requests open until the test releases them.
actor RequestGate {
    private(set) var waiting = 0
    private var isOpen = false
    private var waiters: [CheckedContinuation<Void, Never>] = []

    func pass() async {
        guard !isOpen else { return }
        waiting += 1
        await withCheckedContinuation { waiters.append($0) }
    }

    func release() {
        isOpen = true
        waiters.forEach { $0.resume() }
        waiters.removeAll()
    }
}

final class MockAnvilClient: AnvilFfiClientProtocol, @unchecked Sendable {
    static let svg = "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%2220%22%20height%3D%2210%22%3E%3Crect%20width%3D%2220%22%20height%3D%2210%22%20fill%3D%22%23f00%22%2F%3E%3Cscript%3Edocument.documentElement.innerHTML%3D%27%27%3C%2Fscript%3E%3C%2Fsvg%3E"
    private let lock = NSLock()
    private var _baseUrl: String
    private var _actor: String
    private var _token: String?
    private var _selectedRepo: String?
    private var _observer: StateObserver?
    private var _streamListener: AnvilEventListener?

    private var _startStreamCallCount = 0
    private var _lastMergeArgs: (repo: String, number: UInt64, baseBranch: String, expectedHead: String, typedConfirmation: String)?
    private var _lastPromoteArgs: (repo: String, baseBranch: String, headBranch: String, typedConfirmation: String)?

    private var _loads: [String: Int] = [:]
    private var _requestedImages: [FfiMdImage] = []
    var issueComments: [FfiIssueComment] = []
    var onImageRequest: (@Sendable () -> Void)?
    var imageGate: RequestGate?
    /// Paths whose newest version is the wide image.
    var widened: Set<String> = []
    private var _protectionError: FfiError?

    var gate: RequestGate?
    /// Holds the checks of a commit open.
    var checksGate: RequestGate?
    var checksError: FfiError?
    var checkState = "pass"
    /// What the core says about merging any pull request with checks.
    var offered = true
    /// Holds the answer about merging open.
    var offerGate: RequestGate?
    /// Holds only the capability check open.
    var supportGate: RequestGate?
    /// Branches that moved since the screens loaded them.
    var movedRefs: Set<String> = []
    /// Branch checks that get no answer before the server recovers.
    var unansweredChecks = 0
    /// Branches the screens asked about, in order.
    var checkedRefs: [String] = []
    /// Holds the commits of one branch open.
    var slowCommits: (ref: String, gate: RequestGate)?
    /// Holds one page of a two-page-or-longer commit log open.
    var slowPage: (skip: UInt32, gate: RequestGate)?
    /// Keeps the first snapshot back, so only replies fill the lists.
    var snapshotsAreSilent = false
    /// Leaves the first connection to the test.
    var streamIsSilent = false
    var version = "0.4.0"
    var listReposError: FfiError?
    /// Pull requests with failed checks, and why loading them failed.
    var failing = FfiFailingPrs(pulls: [], problem: nil)
    var stateSubscription: FakeStreamSubscription?
    var streamSubscription: FakeStreamSubscription?
    var caps = FfiCapabilities(
        features: ["browse", "protection", "stats"],
        source: .listed,
        supportsBrowse: true,
        supportsProtection: true,
        supportsStats: true
    )
    var repos: [FfiRepoInfo] = [
        FfiRepoInfo(
            name: "demo",
            path: "/forge/demo.git",
            defaultBranch: "staging",
            branches: ["main", "staging"],
            openIssues: 2,
            openPrs: 1
        ),
    ]
    var events: [FfiForgeEvent] = [
        FfiForgeEvent(
            seq: 10,
            ts: 1_700_000_000,
            repo: "demo",
            kind: "pr.opened",
            actor: "alice",
            dataJson: #"{"number":4,"head":"staging","base":"main"}"#
        ),
    ]
    var samplePR = FfiPullRequest(
        draft: false,
        repo: "demo",
        number: 4,
        issue: 1,
        headBranch: "staging",
        baseBranch: "main",
        title: "release: promote staging to main",
        body: "Summary",
        headSha: "abcdef1234567",
        state: "open",
        labels: ["release"],
        mergeSha: nil,
        createdAt: 1_700_000_000,
        updatedAt: 1_700_000_100,
        mergedAt: nil
    )
    var sampleIssue = FfiIssue(
        repo: "demo",
        number: 1,
        title: "Track native iOS shell",
        body: "Body text",
        state: "open",
        labels: ["apple"],
        createdAt: 1_700_000_000,
        updatedAt: 1_700_000_050,
        closedAt: nil
    )
    var mirrorError: FfiError?

    init(baseUrl: String = "http://127.0.0.1:7781", actor: String = "ui", token: String? = nil) {
        self._baseUrl = baseUrl
        self._actor = actor
        self._token = token
    }

    var currentToken: String? { lock.withLock { _token } }
    var currentSelectedRepo: String? { lock.withLock { _selectedRepo } }
    var startStreamCallCount: Int { lock.withLock { _startStreamCallCount } }
    var lastMergeArgs: (repo: String, number: UInt64, baseBranch: String, expectedHead: String, typedConfirmation: String)? {
        lock.withLock { _lastMergeArgs }
    }
    var lastPromoteArgs: (repo: String, baseBranch: String, headBranch: String, typedConfirmation: String)? {
        lock.withLock { _lastPromoteArgs }
    }

    var protectionError: FfiError? {
        get { lock.withLock { _protectionError } }
        set { lock.withLock { _protectionError = newValue } }
    }

    func loads(_ name: String) -> Int {
        lock.withLock { _loads[name] ?? 0 }
    }

    private func countLoad(_ name: String) {
        lock.withLock { _loads[name, default: 0] += 1 }
    }

    func emitStreamUpdate(_ update: FfiStreamUpdate) {
        let listener = lock.withLock { _streamListener }
        listener?.onUpdate(update: update)
    }

    func emitConnectionState(_ state: FfiConnectionState) {
        let listener = lock.withLock { _streamListener }
        listener?.onStateChange(state: state)
    }

    func emitStreamEnd(_ error: FfiError?) {
        let listener = lock.withLock { _streamListener }
        listener?.onEnd(error: error)
    }

    func emitSnapshot(revision: UInt64, connection: FfiConnectionState, lastError: String? = nil) {
        let observer = lock.withLock { _observer }
        let snap = FfiAppSnapshot(
            revision: revision,
            connection: connection,
            capabilities: caps,
            streamTicks: 0,
            selectedRepo: currentSelectedRepo,
            repos: repos,
            reposMeta: FfiLoadMeta(loading: false, stale: false, error: nil),
            reposSaved: false,
            repoActivity: [:],
            events: events,
            eventsMeta: FfiLoadMeta(loading: false, stale: false, error: nil),
            lastError: lastError
        )
        observer?.onSnapshot(snapshot: snap)
    }

    func actor() -> String { lock.withLock { _actor } }
    func baseUrl() -> String { lock.withLock { _baseUrl } }
    func clearError() {}
    func selectRepo(repo: String?) { lock.withLock { _selectedRepo = repo } }
    func setActor(actor: String) { lock.withLock { _actor = actor } }
    func setToken(token: String?) { lock.withLock { _token = token } }

    func snapshot() -> FfiAppSnapshot {
        FfiAppSnapshot(
            revision: 1,
            connection: .live,
            capabilities: caps,
            streamTicks: 0,
            selectedRepo: currentSelectedRepo,
            repos: repos,
            reposMeta: FfiLoadMeta(loading: false, stale: false, error: nil),
            reposSaved: false,
            repoActivity: [:],
            events: events,
            eventsMeta: FfiLoadMeta(loading: false, stale: false, error: nil),
            lastError: nil
        )
    }

    func subscribeState(observer: StateObserver) throws -> StreamSubscription {
        let sub = FakeStreamSubscription()
        lock.withLock {
            _observer = observer
            stateSubscription = sub
        }
        if !snapshotsAreSilent { observer.onSnapshot(snapshot: snapshot()) }
        return sub
    }

    func startStream(listener: AnvilEventListener) throws -> StreamSubscription {
        let sub = FakeStreamSubscription()
        lock.withLock {
            _startStreamCallCount += 1
            _streamListener = listener
            streamSubscription = sub
        }
        if streamIsSilent { return sub }
        listener.onStateChange(state: .live)
        listener.onUpdate(update: .`init`)
        return sub
    }

    func health() async throws -> FfiHealth {
        await gate?.pass()
        return FfiHealth(ok: true, service: "anvil", version: version, features: caps.features)
    }

    func detectCapabilities() async throws -> FfiCapabilities {
        await supportGate?.pass()
        await gate?.pass()
        return caps
    }

    func restore(saved: String) -> Bool { false }
    func save() -> String? { nil }

    func hasMoved(repo: String, gitRef: String, commit: String) async -> FfiMoved {
        countLoad("moved")
        return lock.withLock {
            checkedRefs.append(gitRef)
            if unansweredChecks > 0 {
                unansweredChecks -= 1
                return .unknown
            }
            return movedRefs.contains("\(repo)/\(gitRef)") ? .yes : .no
        }
    }

    func statsChanged(repo: String, report: FfiStatsReport) async -> FfiMoved {
        await hasMoved(repo: repo, gitRef: report.gitRef, commit: report.stats.commit)
    }

    func recheckPause(attempt: UInt32) async {
        countLoad("pause")
    }

    func listRepos() async throws -> [FfiRepoInfo] {
        countLoad("repos")
        await gate?.pass()
        if let listReposError { throw listReposError }
        return repos
    }

    func failingPrs() async -> FfiFailingPrs {
        countLoad("failing")
        return failing
    }

    func listEvents(repo: String?, limit: UInt32) async throws -> [FfiForgeEvent] {
        countLoad("events")
        await gate?.pass()
        return events
    }

    func listBranches(repo: String) async throws -> [FfiBranch] {
        countLoad("branches")
        return [FfiBranch(name: "main", sha: "1111111", default: true, ahead: 0, behind: 0, summary: "init", author: "alice", timestamp: 1_700_000_000)]
    }

    func getTree(repo: String, refAndPath: String) async throws -> FfiTree {
        countLoad("tree")
        return FfiTree(gitRef: "staging", commit: "abcdef1", path: "", sha: "tree1", entries: [], readme: nil)
    }

    func getBlob(repo: String, refAndPath: String) async throws -> FfiBlob {
        countLoad("blob")
        return FfiBlob(gitRef: "staging", commit: "abcdef1", path: "README.md", name: "README.md", sha: "blob1", size: 12, binary: false, tooLarge: false, lines: 1, content: "# Anvil\n")
    }

    /// Every image the views asked for.
    var requestedImages: [FfiMdImage] { lock.withLock { _requestedImages } }

    func getImage(image: FfiMdImage) async throws -> FfiImage {
        lock.withLock { _requestedImages.append(image) }
        onImageRequest?()
        await imageGate?.pass()
        guard image.path.hasSuffix(".svg") else { throw FfiError.InvalidInput(message: "image format is not supported") }
        let source = image.path == "broken.svg" ? "%3Csvg" : MockAnvilClient.svg
        let scale: Float = image.path == "wide.svg" || widened.contains(image.path) ? 38 : 1
        return FfiImage(dataUrl: "data:image/svg+xml,\(source)", width: 20 * scale, height: 10 * scale)
    }

    func listCommits(repo: String, gitRef: String, skip: UInt32, limit: UInt32) async throws -> FfiCommitLog {
        countLoad("commits")
        if let slowCommits, slowCommits.ref == gitRef { await slowCommits.gate.pass() }
        guard let slowPage else { return FfiCommitLog(gitRef: gitRef, commit: "abcdef1", commits: [], hasMore: false) }
        if slowPage.skip == skip { await slowPage.gate.pass() }
        var first = try await getCommit(repo: repo, sha: "abcdef1").commit
        first.summary = "from \(skip)"
        return FfiCommitLog(gitRef: gitRef, commit: "abcdef1", commits: [first], hasMore: true)
    }

    func getCommit(repo: String, sha: String) async throws -> FfiCommitDetail {
        countLoad("commit")
        return FfiCommitDetail(
            commit: FfiCommitSummary(sha: sha, shortSha: "abcdef1", parents: [], authorName: "alice", authorEmail: "alice@example.com", authorTime: 1_700_000_000, committerName: "alice", committerEmail: "alice@example.com", committerTime: 1_700_000_000, summary: "init", body: ""),
            files: [],
            stats: FfiDiffStats(filesChanged: 0, additions: 0, deletions: 0),
            diff: "",
            diffTruncated: false
        )
    }

    func compare(repo: String, base: String, head: String, threeDot: Bool) async throws -> FfiCompare {
        countLoad("compare")
        return FfiCompare(base: base, head: head, baseSha: "0000000", headSha: "abcdef1", mergeBase: "0000000", threeDot: threeDot, aheadBy: 1, behindBy: 0, commits: [], files: [], stats: FfiDiffStats(filesChanged: 1, additions: 2, deletions: 1), diff: "", diffTruncated: false)
    }

    func listIssues(repo: String, openOnly: Bool) async throws -> [FfiIssue] { [sampleIssue] }
    func getIssue(repo: String, number: UInt64) async throws -> FfiIssue { sampleIssue }

    func createIssue(repo: String, title: String, body: String, labels: [String]) async throws -> FfiIssue {
        FfiIssue(repo: repo, number: 2, title: title, body: body, state: "open", labels: labels, createdAt: 1_700_000_200, updatedAt: 1_700_000_200, closedAt: nil)
    }

    func updateIssue(repo: String, number: UInt64, title: String?, body: String?, state: String?, labels: [String]?) async throws -> FfiIssue {
        FfiIssue(
            repo: repo,
            number: number,
            title: title ?? sampleIssue.title,
            body: body ?? sampleIssue.body,
            state: state ?? sampleIssue.state,
            labels: labels ?? sampleIssue.labels,
            createdAt: sampleIssue.createdAt,
            updatedAt: 1_700_000_300,
            closedAt: state == "closed" ? 1_700_000_300 : nil
        )
    }

    func listIssueComments(repo: String, number: UInt64) async throws -> [FfiIssueComment] { issueComments }
    func createIssueComment(repo: String, number: UInt64, body: String) async throws -> FfiIssueComment {
        FfiIssueComment(id: 99, repo: repo, number: number, author: actor(), body: body, createdAt: 1_700_000_250, filePath: nil, line: nil, side: nil)
    }

    func listPrs(repo: String, openOnly: Bool) async throws -> [FfiPullRequest] { [samplePR] }
    func getPr(repo: String, number: UInt64) async throws -> FfiPullRequest { samplePR }

    func createPr(repo: String, issue: UInt64?, headBranch: String, baseBranch: String, title: String, body: String) async throws -> FfiPullRequest {
        FfiPullRequest(draft: false, repo: repo, number: 5, issue: issue, headBranch: headBranch, baseBranch: baseBranch, title: title, body: body, headSha: "abcdef1", state: "open", labels: [], mergeSha: nil, createdAt: 1_700_000_200, updatedAt: 1_700_000_200, mergedAt: nil)
    }

    func updatePr(repo: String, number: UInt64, title: String?, body: String?) async throws -> FfiPullRequest {
        FfiPullRequest(draft: samplePR.draft, repo: repo, number: number, issue: samplePR.issue, headBranch: samplePR.headBranch, baseBranch: samplePR.baseBranch, title: title ?? samplePR.title, body: body ?? samplePR.body, headSha: samplePR.headSha, state: samplePR.state, labels: samplePR.labels, mergeSha: samplePR.mergeSha, createdAt: samplePR.createdAt, updatedAt: 1_700_000_300, mergedAt: samplePR.mergedAt)
    }

    func getPrDiff(repo: String, number: UInt64) async throws -> FfiPrDiff {
        let raw = "diff --git a/a.swift b/a.swift\n--- a/a.swift\n+++ b/a.swift\n@@ -1 +1 @@\n-old\n+new\n"
        return FfiPrDiff(raw: raw, files: parseUnifiedDiff(rawDiff: raw), totalAdditions: 1, totalDeletions: 1)
    }

    func listPrComments(repo: String, number: UInt64) async throws -> [FfiIssueComment] { [] }
    func createPrComment(repo: String, number: UInt64, body: String, anchor: FfiLineAnchor?) async throws -> FfiIssueComment {
        FfiIssueComment(
            id: 101,
            repo: repo,
            number: number,
            author: actor(),
            body: body,
            createdAt: 1_700_000_250,
            filePath: anchor?.filePath,
            line: anchor?.line,
            side: anchor.map { $0.side == .old ? "old" : "new" }
        )
    }

    func mergePr(repo: String, number: UInt64, baseBranch: String, expectedHead: String, typedConfirmation: String) async throws -> FfiPullRequest {
        guard expectedHead == samplePR.headSha else {
            throw FfiError.HeadChanged(message: "New commits were pushed")
        }
        lock.withLock {
            _lastMergeArgs = (repo: repo, number: number, baseBranch: baseBranch, expectedHead: expectedHead, typedConfirmation: typedConfirmation)
        }
        return FfiPullRequest(draft: samplePR.draft, repo: repo, number: number, issue: samplePR.issue, headBranch: samplePR.headBranch, baseBranch: baseBranch, title: samplePR.title, body: samplePR.body, headSha: samplePR.headSha, state: "merged", labels: samplePR.labels, mergeSha: "deadbeef", createdAt: samplePR.createdAt, updatedAt: 1_700_000_400, mergedAt: 1_700_000_400)
    }

    func promote(repo: String, baseBranch: String, headBranch: String, typedConfirmation: String, listener: PromoteListener?) async throws -> FfiPullRequest {
        lock.withLock {
            _lastPromoteArgs = (repo: repo, baseBranch: baseBranch, headBranch: headBranch, typedConfirmation: typedConfirmation)
        }
        listener?.onStep(step: .find)
        listener?.onStep(step: .merge(prNumber: 4))
        listener?.onStep(step: .done(prNumber: 4, mergeSha: "deadbeef"))
        return try await mergePr(repo: repo, number: 4, baseBranch: baseBranch, expectedHead: samplePR.headSha, typedConfirmation: typedConfirmation)
    }

    func listChecks(repo: String, sha: String) async throws -> [FfiCheckRun] {
        countLoad("checks:\(sha)")
        await checksGate?.pass()
        if let checksError { throw checksError }
        return [FfiCheckRun(repo: repo, sha: sha, name: "ci", state: checkState, summary: "ok", updatedAt: 1_700_000_100)]
    }

    func mergeOffers(repo: String, pulls: [FfiShownPull]) async -> [UInt64] {
        guard !pulls.isEmpty else { return [] }
        let numbers = offered ? pulls.map(\.pr.number) : []
        countLoad("offer")
        await offerGate?.pass()
        return numbers
    }

    func getProtection(repo: String) async throws -> FfiBranchProtection {
        countLoad("protection")
        if let protectionError { throw protectionError }
        return FfiBranchProtection(repo: repo, protectedBranches: ["main"], requireChecks: ["ci"], ownerTokenSet: true, rejectCoAuthoredBy: true, updatedAt: 1_700_000_000)
    }

    func updateProtection(repo: String, protectedBranches: [String]?, requireChecks: [String]?, rejectCoAuthoredBy: Bool?) async throws -> FfiBranchProtection {
        FfiBranchProtection(repo: repo, protectedBranches: protectedBranches ?? ["main"], requireChecks: requireChecks ?? [], ownerTokenSet: true, rejectCoAuthoredBy: rejectCoAuthoredBy ?? false, updatedAt: 1_700_000_500)
    }

    func mirrorPush(repo: String, remoteUrl: String, branch: String) async throws -> FfiMirrorPushResult {
        if let err = lock.withLock({ mirrorError }) {
            throw err
        }
        return FfiMirrorPushResult(sha: "cafebabe")
    }

    func searchRepo(repo: String, query: String, gitRef: String?, limit: UInt32?) async throws -> FfiRepoSearch {
        countLoad("search")
        return FfiRepoSearch(repo: repo, gitRef: gitRef ?? "staging", commit: "abcdef1", query: query, files: [FfiFileHit(repo: repo, path: "README.md")], matches: [], truncated: false)
    }

    func searchAll(query: String, limit: UInt32?) async throws -> FfiGlobalSearch {
        FfiGlobalSearch(query: query, files: [FfiFileHit(repo: "demo", path: "README.md")], matches: [], truncated: false, reposSearched: 1, reposFailed: [])
    }

    func getStats(repo: String, gitRef: String?) async throws -> FfiStatsReport {
        countLoad("stats")
        await gate?.pass()
        return FfiStatsReport(
            gitRef: gitRef ?? "staging",
            cached: false,
            computedAt: 1_700_000_000,
            stats: FfiRepoStats(
                version: 1,
                commit: "abcdef1",
                commitTime: 1_700_000_000,
                files: 10,
                skippedFiles: 0,
                loc: FfiLocSummary(prodLoc: 800, testLoc: 200, docsLoc: 100, configLoc: 50, totalLoc: 1150, testPct: 20.0),
                languages: [FfiLanguageStat(language: "Swift", files: 8, loc: 800, bytes: 24000, locPct: 80.0, bytesPct: 80.0)],
                largestFiles: [],
                hotspots14d: [],
                gatekeeper: FfiGatekeeperBaselines(ratchets: [], baselines: [])
            ),
            checks: FfiChecksSummary(state: "pass", total: 1, passed: 1, failed: 0, skipped: 0, pending: 0, runs: [])
        )
    }
}
