import AnvilFFI
import SwiftUI

/// Pull Request detail matching `dist/@/views/pr.js`:
/// Conversation (body, timeline, linked issue comments, inline comment links, merge box + meta rail),
/// Files (DiffViewerView + inline diff comments), Checks tab, and Merge confirmation sheet.
public struct PullRequestDetailView: View {
    @Environment(\.anvilPalette) private var palette
    @State private var isWide = false

    let store: AnvilAppStore
    let repo: String
    let number: UInt64
    let onNavigate: (RepoRoute) -> Void

    @State private var selectedTab: PRDetailTab
    @State private var focusFile: String?
    @State private var pr: FfiPullRequest?
    @State private var checks: [FfiCheckRun] = []
    @State private var checksUnavailable = false
    @State private var diff: FfiPrDiff?
    @State private var prComments: [FfiIssueComment] = []
    @State private var prCommentsSupported = true
    @State private var linkedComments: [FfiIssueComment] = []
    @State private var repoEvents: [FfiForgeEvent] = []
    @State private var isLoading = false
    @State private var isLoadingDiff = false
    @State private var loadError: String?
    @State private var commentBusy = false
    @State private var commentError: String?
    @State private var showMergeSheet = false
    @State private var showEditSheet = false
    @State private var loads = PullLoadGate()

    public init(
        store: AnvilAppStore,
        repo: String,
        number: UInt64,
        initialTab: PRDetailTab = .conversation,
        focusFile: String? = nil,
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.number = number
        self.onNavigate = onNavigate
        self._selectedTab = State(initialValue: initialTab)
        self._focusFile = State(initialValue: focusFile)
    }

    private var inlineComments: [FfiIssueComment] {
        prComments.filter { $0.filePath != nil && $0.line != nil && $0.side != nil }
    }

    private var generalPrComments: [FfiIssueComment] {
        prComments.filter { $0.filePath == nil }
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if isLoading && pr == nil {
                    AnvilLoadingView("loading PR #\(number)…")
                } else if let loadError {
                    AnvilErrorBanner(loadError) {
                        Task { await loadMain() }
                    }
                } else if let pr {
                    let summary = summarizeCheckRuns(runs: checks)

                    headerSection(pr: pr, summary: summary)

                    Picker("Section", selection: $selectedTab) {
                        Text("Conversation").tag(PRDetailTab.conversation)
                        Text(diff.map { "Files \($0.files.count)" } ?? "Files").tag(PRDetailTab.files)
                        Text(summary.total > 0 ? "Checks \(summary.total)" : "Checks").tag(PRDetailTab.checks)
                    }
                    .pickerStyle(.segmented)

                    switch selectedTab {
                    case .conversation:
                        conversationTab(pr: pr, summary: summary)
                    case .files:
                        filesTab(pr: pr)
                    case .checks:
                        checksTab()
                    }
                }
            }
            .padding(Metrics.sheet)
        }
        .background(palette.bg)
        .onGeometryChange(for: Bool.self) { $0.size.width >= 760 } action: { isWide = $0 }
        .navigationTitle("PR #\(number)")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .refreshable {
            await loadMain()
            if selectedTab == .files {
                await loadDiff()
            }
        }
        .task(id: "\(repo):\(number):\(store.liveRefreshToken)") {
            await loadMain()
        }
        .task(id: "\(selectedTab.rawValue):\(pr?.headSha ?? "")") {
            if selectedTab == .files {
                await loadDiff()
            }
        }
        .sheet(isPresented: $showMergeSheet) {
            if let pr, pr.displayState == "open" {
                MergePullRequestSheet(store: store, pr: pr, runs: checksUnavailable ? nil : checks) { merged in
                    adopt(merged)
                }
            }
        }
        .sheet(isPresented: $showEditSheet) {
            if let pr {
                EditPullRequestSheet(store: store, pr: pr) { updated in
                    adopt(updated)
                    // Reload head-bound checks (and the diff via the head-keyed task) for what was saved.
                    Task { await loadMain() }
                }
            }
        }
    }

    private func headerSection(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        VStack(alignment: .leading, spacing: Metrics.inline) {
            HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
                Text(pr.title).font(.headline).foregroundStyle(palette.fg)
                Spacer(minLength: 0)
                StatePill.forState(pr.displayState)
                Button { showEditSheet = true } label: {
                    Label("Edit", systemImage: "pencil").labelStyle(.iconOnly)
                        .frame(minWidth: 36, minHeight: 36)
                }
                .accessibilityLabel("Edit pull request")
            }
            HStack(spacing: Metrics.inline) {
                InlineFact("arrow.triangle.pull", "#\(pr.number)").foregroundStyle(palette.link)
                InlineFact("arrow.triangle.branch", "\(pr.headBranch) → \(pr.baseBranch)")
                    .foregroundStyle(palette.cyan)
                Text(AnvilFormatter.ago(pr.createdAt)).font(.caption)
                    .foregroundStyle(palette.mute).fixedSize()
                if selectedTab != .checks { CheckActivity(runs: checks, live: store.connectionState == .live && pr.state == "open") }
                CheckDotsView(summary: summary)
            }
            LabelPillsView(pr.labels)
        }
    }

    @ViewBuilder
    private func conversationTab(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        if isWide {
            HStack(alignment: .top, spacing: 16) {
                conversationMainColumn(pr: pr, summary: summary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                metaRail(pr: pr, summary: summary)
                    .frame(width: 240)
            }
        } else {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 12) {
                    if let issue = pr.issue {
                        Button("Issue #\(issue)") { onNavigate(.issue(repo: repo, number: issue)) }
                            .foregroundStyle(palette.link).buttonStyle(.plain)
                    }
                    Text(AnvilFormatter.shortSha(pr.headSha)).anvilMono(12).foregroundStyle(palette.cyan)
                        .textSelection(.enabled)
                    Spacer()
                    if checksUnavailable { Text("Checks unavailable").foregroundStyle(palette.amber) }
                    else { ChecksSummaryLine(summary: summary) }
                }
                .font(.caption)
                conversationMainColumn(pr: pr, summary: summary)
            }
        }
    }

    private func conversationMainColumn(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Group {
                if pr.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Text("no description")
                        .font(.system(size: 13))
                        .foregroundStyle(palette.mute)
                } else {
                    MarkdownBlockView(pr.body, repo: repo, gitRef: pr.headBranch, commits: store.capabilities.supportsBrowse, navigate: onNavigate)
                }
            }
            .anvilCard(palette)

            let timeline = pullTimeline(events: repoEvents, number: pr.number, head: pr.headSha)
            if !timeline.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(timeline, id: \.seq) { ev in
                        HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
                            Text(ev.detail).foregroundStyle(palette.runColor(ev.checkClass))
                            if let sha = ev.sha {
                                Text(sha).anvilMono(12).foregroundStyle(palette.cyan)
                            }
                            Spacer(minLength: 0)
                            Text("\(ev.actor) · \(AnvilFormatter.ago(ev.ts))")
                                .foregroundStyle(palette.mute)
                        }
                        .font(.caption)
                    }
                }
                .anvilCard(palette)
            }

            if let issueNum = pr.issue, !linkedComments.isEmpty {
                ForEach(linkedComments, id: \.id) { c in
                    commentCard(author: c.author, subtitle: "on #\(issueNum)", createdAt: c.createdAt, body: c.body, gitRef: pr.headBranch) {
                        onNavigate(.issue(repo: repo, number: issueNum))
                    }
                }
            }

            ForEach(generalPrComments, id: \.id) { c in
                commentCard(author: c.author, subtitle: nil, createdAt: c.createdAt, body: c.body, gitRef: pr.headBranch, onTapLink: nil)
            }

            ForEach(inlineComments, id: \.id) { c in
                if let path = c.filePath, let line = c.line {
                    let suffix = c.side == "old" ? " (old)" : ""
                    commentCard(author: c.author, subtitle: "on \(path):\(line)\(suffix)", createdAt: c.createdAt, body: c.body, gitRef: pr.headBranch) {
                        focusFile = path
                        selectedTab = .files
                    }
                }
            }

            mergeBox(pr: pr, summary: summary)

            let commentTargetIssue = pr.issue
            let draftKey = commentTargetIssue.map { "c:\(repo)#\($0)" } ?? "prc:\(repo)#\(number)"
            let binding = Binding(
                get: { store.draft(for: draftKey) },
                set: { store.setDraft($0, for: draftKey) }
            )
            if commentTargetIssue != nil || prCommentsSupported {
                MarkdownComposerView(
                    text: binding,
                    placeholder: commentTargetIssue.map { "comment on #\($0)" } ?? "comment on PR #\(number)",
                    isBusy: commentBusy,
                    errorMessage: commentError
                ) {
                    Button("Comment") {
                        Task { await postConversationComment(issueNum: commentTargetIssue, draftKey: draftKey) }
                    }
                    .font(.subheadline.weight(.semibold))
                    .anvilPrimary()
                    .disabled(commentBusy || store.draft(for: draftKey).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    private func commentCard(
        author: String,
        subtitle: String?,
        createdAt: Int64,
        body: String,
        gitRef: String,
        onTapLink: (() -> Void)?
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Text(author)
                    .anvilMono(12, weight: .bold)
                    .foregroundStyle(palette.fg)
                if let subtitle {
                    if let onTapLink {
                        Button(subtitle, action: onTapLink)
                            .anvilMono(11, weight: .semibold)
                            .foregroundStyle(palette.link)
                            .buttonStyle(.plain)
                    } else {
                        Text(subtitle)
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                    }
                }
                Text("· \(AnvilFormatter.ago(createdAt))")
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
            }
            MarkdownBlockView(body, repo: repo, gitRef: gitRef, commits: store.capabilities.supportsBrowse, navigate: onNavigate)
        }
        .anvilCard(palette)
    }

    private func metaRail(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            metaRow("State", value: pr.displayState)
            metaRow("branches", value: "\(pr.headBranch) → \(pr.baseBranch)")
            metaRow("head", value: AnvilFormatter.shortSha(pr.headSha), tint: palette.cyan)
            HStack {
                Text("checks").font(.caption.weight(.medium)).foregroundStyle(palette.mute)
                Spacer()
                if checksUnavailable { Text("Checks unavailable").foregroundStyle(palette.amber) }
                else { ChecksSummaryLine(summary: summary) }
            }
            if let issueNum = pr.issue {
                HStack {
                    Text("linked").font(.caption.weight(.medium)).foregroundStyle(palette.mute)
                    Spacer()
                    Button("#\(issueNum)") {
                        onNavigate(.issue(repo: repo, number: issueNum))
                    }
                    .anvilMono(12, weight: .semibold)
                    .foregroundStyle(palette.link)
                    .buttonStyle(.plain)
                }
            }
        }
        .anvilCard(palette)
    }

    private func metaRow(_ title: String, value: String, tint: Color? = nil) -> some View {
        HStack {
            Text(title).font(.caption.weight(.medium)).foregroundStyle(palette.mute)
            Spacer()
            Text(value).anvilMono(12).foregroundStyle(tint ?? palette.fg)
        }
    }

    @ViewBuilder
    private func mergeBox(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        if pr.state == "merged" {
            HStack(spacing: 8) {
                StatePill("merged", tone: .merged)
                Text("into \(pr.baseBranch)")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.fg)
                if let sha = pr.mergeSha {
                    Text("as \(AnvilFormatter.shortSha(sha))")
                        .anvilMono(12)
                        .foregroundStyle(palette.cyan)
                }
                Spacer()
            }
            .anvilCard(palette)
        } else if pr.displayState == "draft" {
            Label("Draft · Mark ready before merging", systemImage: "pencil.line")
                .foregroundStyle(palette.amber)
                .font(.subheadline)
        } else if pr.state == "open" {
            let isProtected = isProtectedMergeBase(branch: pr.baseBranch)
            VStack(alignment: .leading, spacing: 8) {
                Text(checkStatusNote(runs: checksUnavailable ? nil : checks))
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(palette.checkTone(checksUnavailable ? nil : checks))
                HStack(spacing: 8) {
                    Text("\(pr.headBranch) → \(pr.baseBranch)")
                        .anvilMono(12, weight: .semibold)
                        .foregroundStyle(palette.cyan)
                    if isProtected {
                        Label("protected", systemImage: "shield.lefthalf.filled")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(palette.amber)
                    }
                    Spacer()
                    Button(isProtected ? "Merge into \(pr.baseBranch)…" : "Merge") {
                        showMergeSheet = true
                    }
                    .font(.subheadline.weight(.semibold))
                    .anvilPrimary(isProtected ? palette.amber : palette.mergeTint(checksUnavailable ? nil : checks))
                }
            }
            .anvilCard(palette, highlighted: isProtected ? palette.amber.opacity(0.7) : nil)
        }
    }

    @ViewBuilder
    private func filesTab(pr: FfiPullRequest) -> some View {
        if isLoadingDiff && diff == nil {
            AnvilLoadingView("loading diff…")
        } else if let diff {
            let config = DiffInlineCommentConfig(
                comments: inlineComments,
                canAdd: prCommentsSupported,
                draftKeyPrefix: "lc:\(repo)#\(pr.number)"
            ) { anchor, body in
                let posted = try await store.createPullRequestComment(repo: repo, number: pr.number, body: body, anchor: anchor)
                if !prComments.contains(where: { $0.id == posted.id }) {
                    prComments.append(posted)
                }
            }
            DiffViewerView(
                store: store,
                files: diff.files,
                truncated: false,
                focusFile: focusFile,
                inlineConfig: config
            )
        } else {
            AnvilEmptyState("no changes")
        }
    }

    @ViewBuilder
    private func checksTab() -> some View {
        let ordered = sortCheckRuns(runs: checks)
        if checksUnavailable {
            AnvilEmptyState(isLoading ? "Loading checks…" : "Checks unavailable")
        } else if ordered.isEmpty {
            AnvilEmptyState("No checks reported")
        } else {
            VStack(spacing: 0) {
                ForEach(ordered, id: \.name) { run in
                    HStack(alignment: .top, spacing: 10) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(run.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(palette.fg)
                            if !run.summary.isEmpty {
                                Text(run.summary)
                                    .font(.caption)
                                    .foregroundStyle(palette.mute)
                            }
                        }
                        Spacer()
                        CheckActivity(runs: [run], live: store.connectionState == .live && pr?.state == "open")
                        Text(AnvilFormatter.ago(run.updatedAt))
                            .font(.caption)
                            .foregroundStyle(palette.mute)
                        StatePill.forCheckState(run.state)
                    }
                    .padding(.vertical, 9)

                    if run.name != ordered.last?.name {
                        Divider().overlay(palette.line)
                    }
                }
            }
        }
    }

    private func loadMain() async {
        let ticket = loads.begin()
        isLoading = true
        loadError = nil
        defer { if loads.accepts(ticket) { isLoading = false } }
        do {
            let loadedPR = try await store.getPullRequest(repo: repo, number: number)
            guard !Task.isCancelled, loads.accepts(ticket) else { return }
            show(loadedPR)

            async let checksTask = try? store.listChecks(repo: repo, sha: loadedPR.headSha)
            async let eventsTask = try? store.listEvents(repo: repo, limit: 200)
            async let prCommentsResult: Result<[FfiIssueComment], Error> = {
                do { return .success(try await store.listPullRequestComments(repo: repo, number: number)) }
                catch { return .failure(error) }
            }()
            async let issueCommentsTask: [FfiIssueComment]? = {
                guard let issueNum = loadedPR.issue else { return nil }
                return try? await store.listIssueComments(repo: repo, number: issueNum)
            }()

            let (loadedChecks, loadedEvents, prcRes, loadedLinked) = await (checksTask, eventsTask, prCommentsResult, issueCommentsTask)
            // A newer refresh may have loaded another head meanwhile; never publish this head's checks over it.
            guard !Task.isCancelled, loads.accepts(ticket, fetchedHead: loadedPR.headSha, currentHead: pr?.headSha) else { return }
            checksUnavailable = loadedChecks == nil
            checks = loadedChecks ?? []
            if let loadedEvents { repoEvents = loadedEvents }
            if let loadedLinked { linkedComments = loadedLinked }
            switch prcRes {
            case let .success(list):
                prComments = list
                prCommentsSupported = true
            case let .failure(err):
                if AnvilFormatter.isHttpNotFound(err) {
                    prCommentsSupported = false
                }
            }
        } catch {
            if loads.accepts(ticket) {
                loadError = AnvilFormatter.errorMessage(error)
            }
        }
    }

    /// Publishes a PR from outside a load (edit or merge response): in-flight loads started before it
    /// may carry an older PR, so they are dropped before it is shown.
    private func adopt(_ next: FfiPullRequest) {
        _ = loads.begin()
        isLoading = false
        show(next)
    }

    /// Shows `next`, dropping every head-bound result (checks, diff, merge sheet, in-flight diff load)
    /// when its head differs from the one on screen, so no evidence for another commit is ever shown.
    private func show(_ next: FfiPullRequest) {
        if pr?.headSha != next.headSha {
            checks = []
            checksUnavailable = true
            showMergeSheet = false
            diff = nil
            isLoadingDiff = false
            loads.dropDiff()
        }
        pr = next
    }

    private func loadDiff() async {
        guard let head = pr?.headSha else { return }
        let ticket = loads.beginDiff()
        isLoadingDiff = true
        defer { if loads.acceptsDiff(ticket) { isLoadingDiff = false } }
        do {
            let loaded = try await store.getPullRequestDiff(repo: repo, number: number)
            // A newer diff load or a head change may have happened meanwhile; never publish over it.
            guard !Task.isCancelled, loads.acceptsDiff(ticket, fetchedHead: head, currentHead: pr?.headSha) else { return }
            diff = loaded
        } catch {
            if loads.acceptsDiff(ticket, fetchedHead: head, currentHead: pr?.headSha) {
                loadError = AnvilFormatter.errorMessage(error)
            }
        }
    }

    private func postConversationComment(issueNum: UInt64?, draftKey: String) async {
        let text = store.draft(for: draftKey).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        commentBusy = true
        commentError = nil
        defer { commentBusy = false }
        do {
            if let issueNum {
                let posted = try await store.createIssueComment(repo: repo, number: issueNum, body: text)
                if !linkedComments.contains(where: { $0.id == posted.id }) {
                    linkedComments.append(posted)
                }
            } else {
                let posted = try await store.createPullRequestComment(repo: repo, number: number, body: text, anchor: nil)
                if !prComments.contains(where: { $0.id == posted.id }) {
                    prComments.append(posted)
                }
            }
            store.clearDraft(for: draftKey)
        } catch {
            commentError = AnvilFormatter.errorMessage(error)
        }
    }
}

/// Orders overlapping PR detail loads (pull-to-refresh, live refresh): only the newest load may
/// publish, and its checks only while the shown PR still has the head they were fetched for.
/// Diff loads are ordered the same way on their own generation, which a head change also advances.
public struct PullLoadGate: Sendable {
    public private(set) var generation = 0
    public private(set) var diffGeneration = 0

    public init() {}

    public mutating func begin() -> Int {
        generation += 1
        return generation
    }

    public func accepts(_ ticket: Int) -> Bool {
        ticket == generation
    }

    public func accepts(_ ticket: Int, fetchedHead: String, currentHead: String?) -> Bool {
        accepts(ticket) && fetchedHead == currentHead
    }

    public mutating func beginDiff() -> Int {
        diffGeneration += 1
        return diffGeneration
    }

    /// The shown head changed: every diff load already in flight is for another commit.
    public mutating func dropDiff() {
        diffGeneration += 1
    }

    public func acceptsDiff(_ ticket: Int) -> Bool {
        ticket == diffGeneration
    }

    public func acceptsDiff(_ ticket: Int, fetchedHead: String, currentHead: String?) -> Bool {
        acceptsDiff(ticket) && fetchedHead == currentHead
    }
}

/// PR edit form state pinned to the title and body as they stood when the editor opened, so a live
/// refresh of the PR never makes an untouched field look edited.
public struct PrEditDraft: Sendable {
    public private(set) var openedTitle: String
    public private(set) var openedBody: String
    public var title: String
    public var body: String

    public init(title: String, body: String) {
        openedTitle = title
        openedBody = body
        self.title = title
        self.body = body
    }

    /// Shared validation against the opened values; only changed fields are sent.
    public var edit: FfiPrEdit {
        validatePrEdit(openedTitle: openedTitle, openedBody: openedBody, title: title, body: body)
    }

    /// Records that `submitted` was saved and the server now holds `title`/`body`. Returns true when the
    /// editor may close. Each field the user left alone during the request adopts the server value, so a
    /// concurrent remote edit is never sent back stale; a field typed into meanwhile stays as a pending edit.
    public mutating func didSave(_ submitted: PrEditDraft, title savedTitle: String, body savedBody: String) -> Bool {
        let titleUntouched = title == submitted.title
        let bodyUntouched = body == submitted.body
        if titleUntouched { title = savedTitle }
        if bodyUntouched { body = savedBody }
        openedTitle = savedTitle
        openedBody = savedBody
        return titleUntouched && bodyUntouched
    }
}

/// Merge confirmation sheet enforcing typed branch-name confirmation for protected bases via `AnvilFFI`.
struct MergePullRequestSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let pr: FfiPullRequest
    let runs: [FfiCheckRun]?
    let onMerged: (FfiPullRequest) -> Void

    @State private var typed = ""
    @State private var isBusy = false
    @State private var errorMessage: String?

    var body: some View {
        let isProtected = isProtectedMergeBase(branch: pr.baseBranch)
        let ready = !isProtected || typed == pr.baseBranch

        NavigationStack {
            VStack(alignment: .leading, spacing: 14) {
                Label("Merge #\(pr.number) into \(pr.baseBranch)", systemImage: isProtected ? "lock" : "arrow.triangle.merge")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(isProtected ? palette.amber : palette.fg)

                ChecksMetaBanner(runs: runs)

                Text("\(pr.headBranch) → \(pr.baseBranch)")
                    .anvilMono(12)
                    .foregroundStyle(palette.cyan)

                if isProtected {
                    ProtectedConfirmField(baseBranch: pr.baseBranch, typed: $typed)
                }

                if let errorMessage {
                    AnvilErrorBanner(errorMessage)
                }

                Spacer()

                HStack {
                    Button("Cancel") { dismiss() }
                        .font(.system(size: 12))
                        .buttonStyle(.bordered)
                        .disabled(isBusy)
                    Spacer()
                    if isBusy {
                        ProgressView().controlSize(.small)
                    }
                    Button(isProtected ? "Merge into \(pr.baseBranch)" : "Merge") {
                        Task { await confirmMerge() }
                    }
                    .font(.subheadline.weight(.semibold))
                    .anvilPrimary(isProtected ? palette.amber : palette.mergeTint(runs))
                    .disabled(!ready || isBusy)
                }
            }
            .padding(20)
            .background(palette.bg)
            .navigationTitle("Confirm Merge")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
        }
        .presentationDetents([.medium])
    }

    private func confirmMerge() async {
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let merged = try await store.mergePullRequest(
                repo: pr.repo,
                number: pr.number,
                baseBranch: pr.baseBranch,
                typedConfirmation: typed
            )
            onMerged(merged)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

struct EditPullRequestSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let pr: FfiPullRequest
    let onSaved: (FfiPullRequest) -> Void

    @State private var draft: PrEditDraft
    @State private var isBusy = false
    @State private var errorMessage: String?

    init(store: AnvilAppStore, pr: FfiPullRequest, onSaved: @escaping (FfiPullRequest) -> Void) {
        self.store = store
        self.pr = pr
        self.onSaved = onSaved
        self._draft = State(initialValue: PrEditDraft(title: pr.title, body: pr.body))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    TextField("Title", text: $draft.title)
                        .font(.system(size: 14, weight: .semibold))
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    MarkdownComposerView(
                        text: $draft.body,
                        placeholder: "description",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 140
                    ) {
                        EmptyView()
                    }
                }
                .padding(Metrics.sheet)
            }
            .background(palette.bg)
            .navigationTitle("Edit PR #\(pr.number)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await save() }
                    }
                    .disabled(isBusy || draft.edit.error != nil)
                }
            }
        }
    }

    private func save() async {
        let submitted = draft
        let edit = submitted.edit
        guard !isBusy, edit.error == nil else { return }
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let updated = try await store.updatePullRequest(repo: pr.repo, number: pr.number, title: edit.title, body: edit.body)
            onSaved(updated)
            if draft.didSave(submitted, title: updated.title, body: updated.body) {
                dismiss()
            }
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
