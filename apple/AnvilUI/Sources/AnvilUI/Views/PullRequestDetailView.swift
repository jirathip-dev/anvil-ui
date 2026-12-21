import AnvilFFI
import SwiftUI

/// Pull Request detail matching `dist/@/views/pr.js`:
/// Conversation (body, timeline, linked issue comments, inline comment links, merge box + meta rail),
/// Files (DiffViewerView + inline diff comments), Checks tab, and Merge confirmation sheet.
public struct PullRequestDetailView: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.horizontalSizeClass) private var sizeClass

    let store: AnvilAppStore
    let repo: String
    let number: UInt64
    let onNavigate: (RepoRoute) -> Void

    @State private var selectedTab: PRDetailTab
    @State private var focusFile: String?
    @State private var pr: FfiPullRequest?
    @State private var checks: [FfiCheckRun] = []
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

    private var isWide: Bool {
        #if os(macOS)
        return true
        #else
        return sizeClass == .regular
        #endif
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
            .padding(16)
        }
        .background(palette.bg)
        .navigationTitle("PR #\(number)")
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
            if let pr {
                MergePullRequestSheet(store: store, pr: pr, runs: checks) { merged in
                    self.pr = merged
                }
            }
        }
        .sheet(isPresented: $showEditSheet) {
            if let pr {
                EditPullRequestSheet(store: store, pr: pr) { updated in
                    self.pr = updated
                }
            }
        }
    }

    private func headerSection(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(pr.title)
                    .font(.system(size: 16, weight: .bold))
                    .foregroundStyle(palette.fg)
                Text("#\(pr.number)")
                    .anvilMono(14)
                    .foregroundStyle(palette.mute)
                Spacer()
                Button("Edit") {
                    showEditSheet = true
                }
                .anvilMono(12, weight: .semibold)
                .buttonStyle(.bordered)
            }

            HStack(spacing: 8) {
                StatePill.forState(pr.state)
                Text("\(pr.headBranch) → \(pr.baseBranch)")
                    .anvilMono(12)
                    .foregroundStyle(palette.cyan)
                Text(AnvilFormatter.ago(pr.createdAt))
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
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
                metaRail(pr: pr, summary: summary)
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
                    MarkdownBlockView(pr.body)
                }
            }
            .anvilCard(palette)

            let timeline = AnvilFormatter.prTimeline(events: repoEvents, pr: pr)
            if !timeline.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(timeline, id: \.seq) { ev in
                        let desc = AnvilFormatter.describeEvent(ev)
                        HStack(spacing: 6) {
                            Text(ev.kind)
                                .foregroundStyle(palette.cyan)
                            Text(desc.detail)
                                .foregroundStyle(palette.fg)
                            if let sha = desc.sha {
                                Text(sha)
                                    .foregroundStyle(palette.fg)
                            }
                            Text("by \(ev.actor) · \(AnvilFormatter.ago(ev.ts))")
                                .foregroundStyle(palette.mute)
                        }
                        .anvilMono(11)
                    }
                }
                .anvilCard(palette)
            }

            if let issueNum = pr.issue, !linkedComments.isEmpty {
                ForEach(linkedComments, id: \.id) { c in
                    commentCard(author: c.author, subtitle: "on #\(issueNum)", createdAt: c.createdAt, body: c.body) {
                        onNavigate(.issue(repo: repo, number: issueNum))
                    }
                }
            }

            ForEach(generalPrComments, id: \.id) { c in
                commentCard(author: c.author, subtitle: nil, createdAt: c.createdAt, body: c.body, onTapLink: nil)
            }

            ForEach(inlineComments, id: \.id) { c in
                if let path = c.filePath, let line = c.line {
                    let suffix = c.side == "old" ? " (old)" : ""
                    commentCard(author: c.author, subtitle: "on \(path):\(line)\(suffix)", createdAt: c.createdAt, body: c.body) {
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
                    .anvilMono(12, weight: .semibold)
                    .buttonStyle(.borderedProminent)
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
            MarkdownBlockView(body)
        }
        .anvilCard(palette)
    }

    private func metaRail(pr: FfiPullRequest, summary: FfiCheckSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            metaRow("state", value: pr.state)
            metaRow("branches", value: "\(pr.headBranch) → \(pr.baseBranch)")
            metaRow("head", value: AnvilFormatter.shortSha(pr.headSha), tint: palette.cyan)
            HStack {
                Text("checks").anvilMono(11, weight: .bold).foregroundStyle(palette.mute)
                Spacer()
                ChecksSummaryLine(summary: summary)
            }
            if let issueNum = pr.issue {
                HStack {
                    Text("linked").anvilMono(11, weight: .bold).foregroundStyle(palette.mute)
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
            Text(title).font(.system(size: 11, weight: .bold)).foregroundStyle(palette.mute)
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
        } else if pr.state == "open" {
            let isProtected = isProtectedMergeBase(branch: pr.baseBranch)
            VStack(alignment: .leading, spacing: 8) {
                ChecksSummaryLine(summary: summary)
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
                    .anvilMono(12, weight: .semibold)
                    .buttonStyle(.borderedProminent)
                    .tint(isProtected ? palette.amber : palette.green)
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
        if ordered.isEmpty {
            AnvilEmptyState("no checks")
        } else {
            VStack(spacing: 0) {
                ForEach(ordered, id: \.name) { run in
                    HStack(alignment: .top, spacing: 10) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(run.name)
                                .anvilMono(13, weight: .semibold)
                                .foregroundStyle(palette.fg)
                            if !run.summary.isEmpty {
                                Text(run.summary)
                                    .font(.system(size: 11))
                                    .foregroundStyle(palette.mute)
                            }
                        }
                        Spacer()
                        Text(AnvilFormatter.ago(run.updatedAt))
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                        StatePill.forCheckState(run.state)
                    }
                    .padding(.vertical, 9)

                    if run.name != ordered.last?.name {
                        Divider().overlay(palette.line)
                    }
                }
            }
            .anvilCard(palette)
        }
    }

    private func loadMain() async {
        isLoading = true
        loadError = nil
        defer { isLoading = false }
        do {
            let loadedPR = try await store.getPullRequest(repo: repo, number: number)
            pr = loadedPR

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
            if let loadedChecks { checks = loadedChecks }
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
            loadError = AnvilFormatter.errorMessage(error)
        }
    }

    private func loadDiff() async {
        isLoadingDiff = true
        defer { isLoadingDiff = false }
        do {
            diff = try await store.getPullRequestDiff(repo: repo, number: number)
        } catch {
            loadError = AnvilFormatter.errorMessage(error)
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

/// Merge confirmation sheet enforcing typed branch-name confirmation for protected bases via `AnvilFFI`.
struct MergePullRequestSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let pr: FfiPullRequest
    let runs: [FfiCheckRun]
    let onMerged: (FfiPullRequest) -> Void

    @State private var typed = ""
    @State private var isBusy = false
    @State private var errorMessage: String?

    var body: some View {
        let isProtected = isProtectedMergeBase(branch: pr.baseBranch)
        let ready = !isProtected || typed == pr.baseBranch

        NavigationStack {
            VStack(alignment: .leading, spacing: 14) {
                Text("Merge #\(pr.number) into \(pr.baseBranch)\(isProtected ? " ⛨" : "")")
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
                    .anvilMono(12, weight: .semibold)
                    .buttonStyle(.borderedProminent)
                    .tint(isProtected ? palette.amber : palette.green)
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

    @State private var title: String
    @State private var bodyText: String
    @State private var isBusy = false
    @State private var errorMessage: String?

    init(store: AnvilAppStore, pr: FfiPullRequest, onSaved: @escaping (FfiPullRequest) -> Void) {
        self.store = store
        self.pr = pr
        self.onSaved = onSaved
        self._title = State(initialValue: pr.title)
        self._bodyText = State(initialValue: pr.body)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    TextField("Title", text: $title)
                        .font(.system(size: 14, weight: .semibold))
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    MarkdownComposerView(
                        text: $bodyText,
                        placeholder: "description",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 140
                    ) {
                        EmptyView()
                    }
                }
                .padding(16)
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
                    .disabled(isBusy || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    private func save() async {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let updated = try await store.updatePullRequest(repo: pr.repo, number: pr.number, title: trimmed, body: bodyText)
            onSaved(updated)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
