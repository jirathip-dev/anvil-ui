import AnvilFFI
import Foundation
import Observation

/// Top-level sections inside a repository, mirroring `dist/@/views/shell.js`.
public enum RepoSection: String, CaseIterable, Identifiable, Hashable, Sendable {
    case code
    case pulls
    case issues
    case commits
    case branches
    case stats
    case settings

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .code: "Code"
        case .pulls: "PRs"
        case .issues: "Issues"
        case .commits: "Commits"
        case .branches: "Branches"
        case .stats: "Stats"
        case .settings: "Settings"
        }
    }

    public var systemImage: String {
        switch self {
        case .code: "chevron.left.forwardslash.chevron.right"
        case .pulls: "arrow.triangle.pull"
        case .issues: "exclamationmark.circle"
        case .commits: "clock.arrow.circlepath"
        case .branches: "arrow.triangle.branch"
        case .stats: "chart.bar.xaxis"
        case .settings: "gearshape"
        }
    }

    public static func visible(for caps: FfiCapabilities) -> [RepoSection] {
        var out: [RepoSection] = []
        if caps.supportsBrowse { out.append(.code) }
        out.append(.pulls)
        out.append(.issues)
        if caps.supportsBrowse { out.append(.commits) }
        out.append(.branches)
        if caps.supportsStats { out.append(.stats) }
        out.append(.settings)
        return out
    }
}

/// Deep-linkable routes pushed within a repository navigation stack.
public enum RepoRoute: Hashable, Sendable {
    case tree(repo: String, refAndPath: String)
    case blob(repo: String, refAndPath: String, highlightLine: UInt64?)
    case pullRequest(repo: String, number: UInt64, initialTab: PRDetailTab = .conversation, focusFile: String? = nil)
    case issue(repo: String, number: UInt64)
    case commits(repo: String, gitRef: String)
    case commit(repo: String, sha: String)
    case compare(repo: String, base: String, head: String, threeDot: Bool = true)
    case stats(repo: String, gitRef: String?)
    case search(repo: String?, initialQuery: String = "")
}

public enum PRDetailTab: String, CaseIterable, Identifiable, Hashable, Sendable {
    case conversation
    case files
    case checks

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .conversation: "Conversation"
        case .files: "Files"
        case .checks: "Checks"
        }
    }
}

/// Thread-safe holder so `AnvilAppStore.deinit` can cancel UniFFI subscriptions cleanly under Swift 6.
private final class SubscriptionBag: @unchecked Sendable {
    private let lock = NSLock()
    private var stateSub: StreamSubscription?
    private var streamSub: StreamSubscription?

    func setState(_ sub: StreamSubscription?) {
        let old: StreamSubscription? = lock.withLock {
            let prev = stateSub
            stateSub = sub
            return prev
        }
        old?.cancel()
    }

    func setStream(_ sub: StreamSubscription?) {
        let old: StreamSubscription? = lock.withLock {
            let prev = streamSub
            streamSub = sub
            return prev
        }
        old?.cancel()
    }

    func cancelAll() {
        let (s1, s2): (StreamSubscription?, StreamSubscription?) = lock.withLock {
            let a = stateSub
            let b = streamSub
            stateSub = nil
            streamSub = nil
            return (a, b)
        }
        s1?.cancel()
        s2?.cancel()
    }

    deinit {
        cancelAll()
    }
}

private final class WeakStateObserverProxy: StateObserver, @unchecked Sendable {
    weak var store: AnvilAppStore?
    let generation: UInt64

    init(store: AnvilAppStore, generation: UInt64) {
        self.store = store
        self.generation = generation
    }

    func onSnapshot(snapshot: FfiAppSnapshot) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.applySnapshot(snapshot, generation: generation)
        }
    }
}

private final class WeakEventListenerProxy: AnvilEventListener, @unchecked Sendable {
    weak var store: AnvilAppStore?
    let generation: UInt64

    init(store: AnvilAppStore, generation: UInt64) {
        self.store = store
        self.generation = generation
    }

    func onStateChange(state: FfiConnectionState) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleConnectionState(state, generation: generation)
        }
    }

    func onUpdate(update: FfiStreamUpdate) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleStreamUpdate(update, generation: generation)
        }
    }

    func onEnd(error: FfiError?) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleStreamEnd(error, generation: generation)
        }
    }
}

private final class PromoteProgressProxy: PromoteListener, @unchecked Sendable {
    private let handler: @Sendable (FfiPromotionStep) -> Void

    init(_ handler: @escaping @Sendable (FfiPromotionStep) -> Void) {
        self.handler = handler
    }

    func onStep(step: FfiPromotionStep) {
        handler(step)
    }
}

/// Thin `@MainActor @Observable` SwiftUI shell over `AnvilFfiClientProtocol`.
/// Owns no business logic — delegates all HTTP/SSE/reducer/diff/merge/check logic to `AnvilFFI`.
@MainActor
@Observable
public final class AnvilAppStore {
    public typealias ClientFactory = @Sendable (String, String, String?) throws -> any AnvilFfiClientProtocol

    public private(set) var preferences: AnvilPreferences
    public private(set) var hasToken: Bool
    public private(set) var connectionState: FfiConnectionState = .off
    public private(set) var isLiveStreamPaused = false
    public private(set) var capabilities = FfiCapabilities(
        features: [],
        source: .probed,
        supportsBrowse: false,
        supportsProtection: false,
        supportsStats: false
    )
    public private(set) var repos: [FfiRepoInfo] = []
    public private(set) var events: [FfiForgeEvent] = []
    public private(set) var isLoadingRepos = false
    public private(set) var isLoadingEvents = false
    public private(set) var lastError: String?
    public private(set) var snapshotRevision: UInt64 = 0
    public private(set) var streamTicks: UInt64 = 0
    /// Monotonically incremented when SSE ticks or mutations land so active screens know to refetch.
    public private(set) var liveRefreshToken: UInt64 = 0
    public private(set) var serverVersion: String?

    public var selectedRepoName: String? {
        didSet {
            client?.selectRepo(repo: selectedRepoName)
        }
    }

    /// Cached default-branch stats per repo for the repo language strip.
    public private(set) var repoStatsStrip: [String: FfiStatsReport] = [:]
    /// In-memory composer drafts so live SSE ticks never lose half-typed comments or forms.
    public var drafts: [String: String] = [:]

    public let haptics = Haptics()

    private let defaults: UserDefaults
    private let secretStore: any AnvilSecretStore
    private let clientFactory: ClientFactory
    private let subscriptions = SubscriptionBag()
    private var client: (any AnvilFfiClientProtocol)?
    @ObservationIgnored private var drawnImages: [FfiMdImage: (source: FfiImage, drawn: DrawnImage)] = [:]
    private var topLevelRefreshes: UInt64 = 0
    private var streamRefreshTask: Task<Void, Never>?
    private var liveStreamEnded = false
    private var connectionGeneration: UInt64 = 0
    private var streamGeneration: UInt64 = 0

    /// Changes when views should ask again for images that are not pinned to a commit.
    var imageRound: ImageRound {
        ImageRound(connection: connectionGeneration, refresh: liveRefreshToken &+ topLevelRefreshes)
    }

    public var ffiLibraryVersion: String {
        ffiVersion()
    }

    public var sortedRepos: [FfiRepoInfo] {
        AnvilFormatter.sortedRepos(repos, events: events)
    }

    public var lastActivityByRepo: [String: Int64] {
        AnvilFormatter.lastActivityByRepo(events)
    }

    /// True when the live stream is paused, terminated, or offline and should be restarted on foreground return.
    public var needsLiveStreamRestart: Bool {
        isLiveStreamPaused || liveStreamEnded || connectionState == .off || connectionState == .offline
    }

    public init(
        defaults: UserDefaults = .standard,
        secretStore: any AnvilSecretStore = KeychainSecretStore(),
        clientFactory: @escaping ClientFactory = { baseUrl, actor, token in
            try AnvilFfiClient(baseUrl: baseUrl, actor: actor, token: token)
        }
    ) {
        self.defaults = defaults
        self.secretStore = secretStore
        self.clientFactory = clientFactory
        self.preferences = AnvilPreferences.load(from: defaults)
        let savedToken = secretStore.loadToken()
        self.hasToken = savedToken != nil && !(savedToken?.isEmpty ?? true)
    }

    deinit {
        subscriptions.cancelAll()
    }

    // MARK: - Lifecycle & Connection

    public func connect(startLiveStream: Bool = true) async {
        connectionGeneration &+= 1
        streamGeneration &+= 1
        subscriptions.cancelAll()
        streamRefreshTask?.cancel()
        streamRefreshTask = nil
        snapshotRevision = 0
        lastError = nil
        isLoadingRepos = false
        isLoadingEvents = false
        liveStreamEnded = false
        isLiveStreamPaused = !startLiveStream

        let token = secretStore.loadToken()
        hasToken = token != nil && !(token?.isEmpty ?? true)

        do {
            let newClient = try clientFactory(preferences.serverURL, preferences.actor, token)
            self.client = newClient
            drawnImages.removeAll()
            if let selectedRepoName {
                newClient.selectRepo(repo: selectedRepoName)
            }
            let stateSub = try newClient.subscribeState(
                observer: WeakStateObserverProxy(store: self, generation: connectionGeneration)
            )
            subscriptions.setState(stateSub)

            if startLiveStream {
                resumeLiveStream()
            } else {
                connectionState = .off
            }

            await refreshTopLevel()
        } catch {
            self.client = nil
            self.isLiveStreamPaused = false
            self.liveStreamEnded = true
            self.connectionState = .offline
            self.lastError = AnvilFormatter.errorMessage(error)
        }
    }

    public func disconnect() {
        connectionGeneration &+= 1
        streamGeneration &+= 1
        streamRefreshTask?.cancel()
        streamRefreshTask = nil
        subscriptions.cancelAll()
        isLoadingRepos = false
        isLoadingEvents = false
        isLiveStreamPaused = true
        liveStreamEnded = false
        connectionState = .off
    }

    public func pauseLiveStream() {
        isLiveStreamPaused = true
        liveStreamEnded = false
        streamGeneration &+= 1
        streamRefreshTask?.cancel()
        streamRefreshTask = nil
        subscriptions.setStream(nil)
        connectionState = .off
    }

    public func resumeLiveStream() {
        guard let client else { return }
        isLiveStreamPaused = false
        liveStreamEnded = false
        streamGeneration &+= 1
        let generation = streamGeneration
        streamRefreshTask?.cancel()
        streamRefreshTask = nil
        subscriptions.setStream(nil)
        connectionState = .reconnecting
        do {
            let sub = try client.startStream(
                listener: WeakEventListenerProxy(store: self, generation: generation)
            )
            subscriptions.setStream(sub)
        } catch {
            liveStreamEnded = true
            connectionState = .offline
            lastError = AnvilFormatter.errorMessage(error)
        }
    }

    /// Restarts the live stream and refreshes top-level state when returning to the foreground
    /// if the stream was paused or stopped/offline.
    @discardableResult
    public func handleSceneActive() async -> Bool {
        guard client != nil else {
            if connectionState == .offline {
                await connect()
                return true
            }
            return false
        }
        guard needsLiveStreamRestart else { return false }
        resumeLiveStream()
        await refreshTopLevel()
        return true
    }

    public func refreshTopLevel() async {
        guard let client else { return }
        let generation = connectionGeneration
        topLevelRefreshes &+= 1
        isLoadingRepos = true
        isLoadingEvents = true
        defer {
            if generation == connectionGeneration {
                isLoadingRepos = false
                isLoadingEvents = false
            }
        }

        do {
            async let healthTask = try? client.health()
            async let capsTask = client.detectCapabilities()
            async let reposTask = client.listRepos()
            async let eventsTask = client.listEvents(repo: nil, limit: 200)

            let caps = try await capsTask
            guard generation == connectionGeneration else { return }
            capabilities = caps
            let (health, loadedRepos, loadedEvents) = try await (healthTask, reposTask, eventsTask)
            guard generation == connectionGeneration else { return }
            serverVersion = health?.version
            repos = loadedRepos
            events = loadedEvents
            lastError = nil
        } catch {
            guard generation == connectionGeneration else { return }
            lastError = AnvilFormatter.errorMessage(error)
        }
    }

    public func testConnection(url: String, actor: String, token: String?) async throws -> FfiHealth {
        let probe = try clientFactory(url, actor, token)
        return try await probe.health()
    }

    // MARK: - Preferences & Settings

    public func updatePreferences(_ mutate: (inout AnvilPreferences) -> Void, tokenUpdate: String?? = nil) async {
        let oldURL = preferences.serverURL
        let oldActor = preferences.actor
        mutate(&preferences)
        preferences.save(to: defaults)

        var tokenChanged = false
        if let newTokenOpt = tokenUpdate {
            secretStore.saveToken(newTokenOpt)
            let saved = secretStore.loadToken()
            hasToken = saved != nil && !(saved?.isEmpty ?? true)
            tokenChanged = true
        }

        if preferences.serverURL != oldURL {
            repoStatsStrip.removeAll()
            await connect()
        } else {
            let actorChanged = preferences.actor != oldActor
            if actorChanged {
                client?.setActor(actor: preferences.actor)
            }
            if tokenChanged {
                client?.setToken(token: secretStore.loadToken())
            }
            if (actorChanged || tokenChanged), client != nil {
                client?.clearError()
                lastError = nil
                if !isLiveStreamPaused {
                    resumeLiveStream()
                }
                await refreshTopLevel()
            }
        }
    }

    public func cycleScheme() {
        preferences.scheme = preferences.scheme.next()
        preferences.save(to: defaults)
    }

    public func clearError() {
        lastError = nil
        client?.clearError()
    }

    public func repoInfo(named name: String) -> FfiRepoInfo? {
        repos.first(where: { $0.name == name })
    }

    public func draft(for key: String) -> String {
        drafts[key] ?? ""
    }

    public func setDraft(_ value: String, for key: String) {
        if value.isEmpty {
            drafts.removeValue(forKey: key)
        } else {
            drafts[key] = value
        }
    }

    public func clearDraft(for key: String) {
        drafts.removeValue(forKey: key)
    }

    // MARK: - Snapshot & Live Stream Handlers

    func applySnapshot(_ snapshot: FfiAppSnapshot, generation: UInt64) {
        guard generation == connectionGeneration else { return }
        snapshotRevision = snapshot.revision
        capabilities = snapshot.capabilities
        streamTicks = snapshot.streamTicks
        if !snapshot.repos.isEmpty || !snapshot.reposMeta.stale {
            repos = snapshot.repos
        }
        if !snapshot.events.isEmpty || !snapshot.eventsMeta.stale {
            events = snapshot.events
        }
        if let err = snapshot.lastError {
            lastError = err
        }
    }

    func handleConnectionState(_ state: FfiConnectionState, generation: UInt64) {
        guard generation == streamGeneration, !isLiveStreamPaused, !liveStreamEnded else { return }
        connectionState = state
    }

    func handleStreamUpdate(_ update: FfiStreamUpdate, generation: UInt64) {
        guard generation == streamGeneration, !isLiveStreamPaused, !liveStreamEnded else { return }
        switch update {
        case .`init`, .tick:
            liveRefreshToken &+= 1
            streamRefreshTask?.cancel()
            streamRefreshTask = Task { @MainActor [weak self] in
                await self?.refreshReposAndEventsQuietly()
            }
        case .unknown:
            break
        }
    }

    func handleStreamEnd(_ error: FfiError?, generation: UInt64) {
        guard generation == streamGeneration, !isLiveStreamPaused else { return }
        liveStreamEnded = true
        subscriptions.setStream(nil)
        connectionState = .offline
        if let error {
            lastError = AnvilFormatter.errorMessage(error)
        }
    }

    private func refreshReposAndEventsQuietly() async {
        guard let client else { return }
        let generation = connectionGeneration
        if let loadedRepos = try? await client.listRepos(), generation == connectionGeneration {
            repos = loadedRepos
        }
        if let loadedEvents = try? await client.listEvents(repo: nil, limit: 200), generation == connectionGeneration {
            events = loadedEvents
        }
    }

    // MARK: - Thin FFI Action Pass-Throughs

    private func requireClient() throws -> any AnvilFfiClientProtocol {
        guard let client else {
            throw FfiError.Local(message: "Not connected to an Anvil server.")
        }
        return client
    }

    private func bumpLiveAfterMutation() {
        liveRefreshToken &+= 1
    }

    public func loadStatsStripIfNeeded(repo: String) async {
        guard capabilities.supportsStats,
              repoStatsStrip[repo] == nil,
              let def = repoInfo(named: repo)?.defaultBranch,
              let client
        else { return }
        let generation = connectionGeneration
        if let report = try? await client.getStats(repo: repo, gitRef: def), generation == connectionGeneration {
            repoStatsStrip[repo] = report
        }
    }

    public func listEvents(repo: String?, limit: UInt32 = 100) async throws -> [FfiForgeEvent] {
        try await requireClient().listEvents(repo: repo, limit: limit)
    }

    public func listBranches(repo: String) async throws -> [FfiBranch] {
        try await requireClient().listBranches(repo: repo)
    }

    public func getTree(repo: String, refAndPath: String) async throws -> FfiTree {
        try await requireClient().getTree(repo: repo, refAndPath: refAndPath)
    }

    public func getBlob(repo: String, refAndPath: String) async throws -> FfiBlob {
        try await requireClient().getBlob(repo: repo, refAndPath: refAndPath)
    }

    /// Loads and draws a Markdown image; nil means its alt text is shown instead.
    public func drawImage(_ image: FfiMdImage) async -> DrawnImage? {
        let known = drawnImages[image]
        if let known, imageIsPinned(image: image) { return known.drawn }
        let generation = connectionGeneration
        guard let source = try? await client?.getImage(image: image), generation == connectionGeneration
        else { return nil }
        if let known, known.source == source { return known.drawn }
        guard let drawn = await ImageRasterizer.shared.draw(source), generation == connectionGeneration
        else { return nil }
        if drawnImages[image] == nil, drawnImages.count >= 64 { drawnImages.removeAll() }
        drawnImages[image] = (source, drawn)
        return drawn
    }

    public func listCommits(repo: String, gitRef: String, skip: UInt32 = 0, limit: UInt32 = 50) async throws -> FfiCommitLog {
        try await requireClient().listCommits(repo: repo, gitRef: gitRef, skip: skip, limit: limit)
    }

    public func getCommit(repo: String, sha: String) async throws -> FfiCommitDetail {
        try await requireClient().getCommit(repo: repo, sha: sha)
    }

    public func compare(repo: String, base: String, head: String, threeDot: Bool = true) async throws -> FfiCompare {
        try await requireClient().compare(repo: repo, base: base, head: head, threeDot: threeDot)
    }

    public func listIssues(repo: String, openOnly: Bool) async throws -> [FfiIssue] {
        try await requireClient().listIssues(repo: repo, openOnly: openOnly)
    }

    public func getIssue(repo: String, number: UInt64) async throws -> FfiIssue {
        try await requireClient().getIssue(repo: repo, number: number)
    }

    public func createIssue(repo: String, title: String, body: String, labels: [String]) async throws -> FfiIssue {
        let issue = try await requireClient().createIssue(repo: repo, title: title, body: body, labels: labels)
        bumpLiveAfterMutation()
        return issue
    }

    public func updateIssue(
        repo: String,
        number: UInt64,
        title: String? = nil,
        body: String? = nil,
        state: String? = nil,
        labels: [String]? = nil
    ) async throws -> FfiIssue {
        let issue = try await requireClient().updateIssue(
            repo: repo,
            number: number,
            title: title,
            body: body,
            state: state,
            labels: labels
        )
        bumpLiveAfterMutation()
        return issue
    }

    public func listIssueComments(repo: String, number: UInt64) async throws -> [FfiIssueComment] {
        try await requireClient().listIssueComments(repo: repo, number: number)
    }

    public func createIssueComment(repo: String, number: UInt64, body: String) async throws -> FfiIssueComment {
        let comment = try await requireClient().createIssueComment(repo: repo, number: number, body: body)
        bumpLiveAfterMutation()
        return comment
    }

    public func listPullRequests(repo: String, openOnly: Bool) async throws -> [FfiPullRequest] {
        try await requireClient().listPrs(repo: repo, openOnly: openOnly)
    }

    public func getPullRequest(repo: String, number: UInt64) async throws -> FfiPullRequest {
        try await requireClient().getPr(repo: repo, number: number)
    }

    public func createPullRequest(
        repo: String,
        issue: UInt64?,
        headBranch: String,
        baseBranch: String,
        title: String,
        body: String
    ) async throws -> FfiPullRequest {
        let pr = try await requireClient().createPr(
            repo: repo,
            issue: issue,
            headBranch: headBranch,
            baseBranch: baseBranch,
            title: title,
            body: body
        )
        bumpLiveAfterMutation()
        return pr
    }

    public func updatePullRequest(repo: String, number: UInt64, title: String?, body: String?) async throws -> FfiPullRequest {
        let pr = try await requireClient().updatePr(repo: repo, number: number, title: title, body: body)
        bumpLiveAfterMutation()
        return pr
    }

    public func getPullRequestDiff(repo: String, number: UInt64) async throws -> FfiPrDiff {
        try await requireClient().getPrDiff(repo: repo, number: number)
    }

    public func listPullRequestComments(repo: String, number: UInt64) async throws -> [FfiIssueComment] {
        try await requireClient().listPrComments(repo: repo, number: number)
    }

    public func createPullRequestComment(
        repo: String,
        number: UInt64,
        body: String,
        anchor: FfiLineAnchor?
    ) async throws -> FfiIssueComment {
        let comment = try await requireClient().createPrComment(repo: repo, number: number, body: body, anchor: anchor)
        bumpLiveAfterMutation()
        return comment
    }

    public func mergePullRequest(
        repo: String,
        number: UInt64,
        baseBranch: String,
        expectedHead: String,
        typedConfirmation: String
    ) async throws -> FfiPullRequest {
        let pr = try await requireClient().mergePr(
            repo: repo,
            number: number,
            baseBranch: baseBranch,
            expectedHead: expectedHead,
            typedConfirmation: typedConfirmation
        )
        bumpLiveAfterMutation()
        return pr
    }

    /// Merges the PR a sheet was opened for, only at the head commit that was on screen then.
    public func merge(_ target: MergeTarget, typedConfirmation: String) async -> MergeOutcome {
        do {
            return .merged(try await haptics.action(.merged) {
                try await mergePullRequest(
                    repo: target.pr.repo,
                    number: target.pr.number,
                    baseBranch: target.pr.baseBranch,
                    expectedHead: target.pr.headSha,
                    typedConfirmation: typedConfirmation
                )
            })
        } catch let FfiError.HeadChanged(message) {
            return .headMoved(message)
        } catch {
            return .failed(AnvilFormatter.errorMessage(error))
        }
    }

    public func promote(
        repo: String,
        baseBranch: String,
        headBranch: String,
        typedConfirmation: String,
        onStep: @escaping @MainActor (FfiPromotionStep) -> Void
    ) async throws -> FfiPullRequest {
        let proxy = PromoteProgressProxy { step in
            Task { @MainActor in
                onStep(step)
            }
        }
        let pr = try await requireClient().promote(
            repo: repo,
            baseBranch: baseBranch,
            headBranch: headBranch,
            typedConfirmation: typedConfirmation,
            listener: proxy
        )
        bumpLiveAfterMutation()
        return pr
    }

    public func listChecks(repo: String, sha: String) async throws -> [FfiCheckRun] {
        try await requireClient().listChecks(repo: repo, sha: sha)
    }

    public func getProtection(repo: String) async throws -> FfiBranchProtection {
        try await requireClient().getProtection(repo: repo)
    }

    public func updateProtection(
        repo: String,
        protectedBranches: [String]?,
        requireChecks: [String]?,
        rejectCoAuthoredBy: Bool?
    ) async throws -> FfiBranchProtection {
        let result = try await requireClient().updateProtection(
            repo: repo,
            protectedBranches: protectedBranches,
            requireChecks: requireChecks,
            rejectCoAuthoredBy: rejectCoAuthoredBy
        )
        bumpLiveAfterMutation()
        return result
    }

    public func mirrorPush(repo: String, remoteUrl: String, branch: String) async throws -> FfiMirrorPushResult {
        let result = try await requireClient().mirrorPush(repo: repo, remoteUrl: remoteUrl, branch: branch)
        bumpLiveAfterMutation()
        return result
    }

    public func searchRepo(repo: String, query: String, gitRef: String? = nil, limit: UInt32? = nil) async throws -> FfiRepoSearch {
        try await requireClient().searchRepo(repo: repo, query: query, gitRef: gitRef, limit: limit)
    }

    public func searchAll(query: String, limit: UInt32? = nil) async throws -> FfiGlobalSearch {
        try await requireClient().searchAll(query: query, limit: limit)
    }

    public func getStats(repo: String, gitRef: String?) async throws -> FfiStatsReport {
        let generation = connectionGeneration
        let report = try await requireClient().getStats(repo: repo, gitRef: gitRef)
        if generation == connectionGeneration, gitRef == nil || gitRef == repoInfo(named: repo)?.defaultBranch {
            repoStatsStrip[repo] = report
        }
        return report
    }
}
