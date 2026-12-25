import AnvilFFI
import SwiftUI

/// Issue detail matching `dist/@/views/issue.js`: body, comment thread, edit, close/reopen, composer.
public struct IssueDetailView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let number: UInt64
    let onNavigate: ((RepoRoute) -> Void)?

    @State private var issue: FfiIssue?
    @State private var comments: [FfiIssueComment] = []
    @State private var isLoading = false
    @State private var loadError: String?
    @State private var actionBusy = false
    @State private var actionError: String?
    @State private var showEditSheet = false

    public init(store: AnvilAppStore, repo: String, number: UInt64, onNavigate: ((RepoRoute) -> Void)? = nil) {
        self.onNavigate = onNavigate
        self.store = store
        self.repo = repo
        self.number = number
    }

    private var commentDraftKey: String { "c:\(repo)#\(number)" }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if isLoading && issue == nil {
                    AnvilLoadingView("loading #\(number)…")
                } else if let loadError {
                    AnvilErrorBanner(loadError) {
                        Task { await load() }
                    }
                } else if let issue {
                    let isOpen = issue.state == "open"
                    let scope = store.markdownScope(repo: repo, navigate: onNavigate)

                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Image(systemName: "circle.circle").foregroundStyle(isOpen ? palette.green : palette.red)
                            Text("#\(issue.number)").font(.headline).fixedSize()
                            Text(issue.title).font(.headline).foregroundStyle(palette.fg)
                        }

                        HStack(spacing: 8) {
                            StatePill.forState(issue.state)
                            Text("opened \(AnvilFormatter.ago(issue.createdAt))")
                                .font(.system(size: 11))
                                .foregroundStyle(palette.mute)
                            if let closedAt = issue.closedAt {
                                Text("closed \(AnvilFormatter.ago(closedAt))")
                                    .font(.system(size: 11))
                                    .foregroundStyle(palette.mute)
                            }
                        }

                        LabelPillsView(issue.labels)
                    }

                    HStack(spacing: 8) {
                        Spacer()
                        Button("Edit") {
                            showEditSheet = true
                        }
                        .anvilMono(12, weight: .semibold)
                        .buttonStyle(.bordered)
                        .disabled(actionBusy)

                        Button(isOpen ? "Close" : "Reopen") {
                            Task { await toggleState(to: isOpen ? "closed" : "open") }
                        }
                        .anvilMono(12, weight: .semibold)
                        .buttonStyle(.bordered)
                        .disabled(actionBusy)
                    }

                    Text("Description").font(.subheadline.weight(.semibold)).foregroundStyle(palette.mute)
                    Group {
                        if issue.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                            Text("no description")
                                .font(.system(size: 13))
                                .foregroundStyle(palette.mute)
                        } else {
                            MarkdownBlockView(issue.body, scope: scope)
                        }
                    }

                    if !comments.isEmpty {
                        ForEach(comments, id: \.id) { comment in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack(spacing: 6) {
                                    Text(comment.author)
                                        .anvilMono(12, weight: .bold)
                                        .foregroundStyle(palette.fg)
                                    Text("· \(AnvilFormatter.ago(comment.createdAt))")
                                        .anvilMono(11)
                                        .foregroundStyle(palette.mute)
                                }
                                MarkdownBlockView(comment.body, scope: scope)
                            }
                            .anvilCard(palette)
                        }
                    }

                    let draftBinding = Binding(
                        get: { store.draft(for: commentDraftKey) },
                        set: { store.setDraft($0, for: commentDraftKey) }
                    )
                    MarkdownComposerView(
                        text: draftBinding,
                        scope: scope,
                        placeholder: "comment",
                        isBusy: actionBusy,
                        errorMessage: actionError
                    ) {
                        Button(isOpen ? "Close with comment" : "Reopen with comment") {
                            Task { await submitComment(nextState: isOpen ? "closed" : "open") }
                        }
                        .anvilMono(12)
                        .buttonStyle(.bordered)
                        .disabled(actionBusy)

                        Button("Comment") {
                            Task { await submitComment(nextState: nil) }
                        }
                        .anvilMono(12, weight: .semibold)
                        .anvilPrimary()
                        .disabled(actionBusy || store.draft(for: commentDraftKey).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
            }
            .padding(Metrics.sheet)
        }
        .background(palette.bg)
        .navigationTitle(repo)
        .refreshable { await load() }
        .task(id: "\(repo):\(number):\(store.liveRefreshToken)") {
            await load()
        }
        .sheet(isPresented: $showEditSheet) {
            if let issue {
                EditIssueSheet(store: store, issue: issue) { updated in
                    self.issue = updated
                }
            }
        }
    }

    private func load() async {
        isLoading = true
        loadError = nil
        defer { isLoading = false }
        do {
            async let issueTask = store.getIssue(repo: repo, number: number)
            async let commentsTask = store.listIssueComments(repo: repo, number: number)
            let (loadedIssue, loadedComments) = try await (issueTask, commentsTask)
            issue = loadedIssue
            comments = loadedComments
        } catch {
            loadError = AnvilFormatter.errorMessage(error)
        }
    }

    private func toggleState(to state: String) async {
        actionBusy = true
        actionError = nil
        defer { actionBusy = false }
        do {
            issue = try await store.haptics.action(.closedOrReopened) {
                try await store.updateIssue(repo: repo, number: number, state: state)
            }
        } catch {
            actionError = AnvilFormatter.errorMessage(error)
        }
    }

    private func submitComment(nextState: String?) async {
        let text = store.draft(for: commentDraftKey).trimmingCharacters(in: .whitespacesAndNewlines)
        actionBusy = true
        actionError = nil
        defer { actionBusy = false }
        do {
            try await store.haptics.action(nextState == nil ? .commented : .closedOrReopened) {
                if !text.isEmpty {
                    let posted = try await store.createIssueComment(repo: repo, number: number, body: text)
                    if !comments.contains(where: { $0.id == posted.id }) {
                        comments.append(posted)
                    }
                    store.clearDraft(for: commentDraftKey)
                }
                if let nextState {
                    issue = try await store.updateIssue(repo: repo, number: number, state: nextState)
                }
            }
        } catch {
            actionError = AnvilFormatter.errorMessage(error)
        }
    }
}

struct EditIssueSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let issue: FfiIssue
    let onSaved: (FfiIssue) -> Void

    @State private var title: String
    @State private var bodyText: String
    @State private var labelsText: String
    @State private var isBusy = false
    @State private var errorMessage: String?

    init(store: AnvilAppStore, issue: FfiIssue, onSaved: @escaping (FfiIssue) -> Void) {
        self.store = store
        self.issue = issue
        self.onSaved = onSaved
        self._title = State(initialValue: issue.title)
        self._bodyText = State(initialValue: issue.body)
        self._labelsText = State(initialValue: issue.labels.joined(separator: ", "))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    TextField("Title", text: $title)
                        .font(.system(size: 14, weight: .semibold))
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    MarkdownComposerView(
                        text: $bodyText,
                        scope: store.markdownScope(repo: issue.repo),
                        placeholder: "description",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 140
                    ) {
                        EmptyView()
                    }

                    TextField("labels, comma separated", text: $labelsText)
                        .font(.system(size: 13))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))
                }
                .disabled(isBusy)
                .padding(Metrics.sheet)
            }
            .background(palette.bg)
            .navigationTitle("Edit #\(issue.number)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .modifier(SheetEdits(
                dirty: title != issue.title || bodyText != issue.body || labelsText != issue.labels.joined(separator: ", "),
                pending: isBusy
            ))
            .toolbar {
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
            let updated = try await store.haptics.action(nil) {
                try await store.updateIssue(
                    repo: issue.repo,
                    number: issue.number,
                    title: trimmed,
                    body: bodyText,
                    labels: parseProtectionList(text: labelsText)
                )
            }
            onSaved(updated)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
