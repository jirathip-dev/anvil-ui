import AnvilFFI
import SwiftUI

/// Issues list matching `dist/@/views/issues.js` with Open/All toggle, filter, and New Issue sheet.
public struct IssuesView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let onNavigate: (RepoRoute) -> Void

    @State private var openOnly = true
    @State private var query = ""
    @State private var issues: [FfiIssue] = []
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var showNewIssue = false

    public init(store: AnvilAppStore, repo: String, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.repo = repo
        self.onNavigate = onNavigate
    }

    private var filtered: [FfiIssue] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return issues }
        return issues.filter { issue in
            let haystack = "#\(issue.number) \(issue.title) \(issue.labels.joined(separator: " "))".lowercased()
            return haystack.contains(needle)
        }
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Picker("State", selection: $openOnly) {
                        Text("Open").tag(true)
                        Text("All").tag(false)
                    }
                    .pickerStyle(.segmented)
                    .frame(maxWidth: 180)

                    Spacer()

                    Button {
                        showNewIssue = true
                    } label: {
                        Label("New", systemImage: "plus")
                            .font(.system(size: 12, weight: .semibold))
                    }
                    .buttonStyle(.borderedProminent)
                }

                if !issues.isEmpty {
                    FilterFieldBar(text: $query, placeholder: "filter issues")
                }

                if isLoading && issues.isEmpty {
                    AnvilLoadingView("loading issues…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if filtered.isEmpty {
                    AnvilEmptyState(openOnly ? "no open issues" : "no issues")
                } else {
                    VStack(spacing: 0) {
                        ForEach(filtered, id: \.number) { issue in
                            Button {
                                onNavigate(.issue(repo: repo, number: issue.number))
                            } label: {
                                HStack(alignment: .top, spacing: 10) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 5) {
                                            Text("#\(issue.number)")
                                                .anvilMono(13)
                                                .foregroundStyle(palette.mute)
                                            Text(issue.title)
                                                .font(.system(size: 13, weight: .semibold))
                                                .foregroundStyle(palette.fg)
                                        }
                                        .multilineTextAlignment(.leading)

                                        LabelPillsView(issue.labels)

                                        Text("opened \(AnvilFormatter.ago(issue.createdAt)) · updated \(AnvilFormatter.ago(issue.updatedAt))")
                                            .font(.system(size: 11))
                                            .foregroundStyle(palette.mute)
                                    }
                                    Spacer()
                                    StatePill.forState(issue.state)
                                }
                                .padding(.vertical, 10)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if issue.number != filtered.last?.number {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilCard(palette)
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable { await load() }
        .task(id: "\(repo):\(openOnly):\(store.liveRefreshToken)") {
            await load()
        }
        .sheet(isPresented: $showNewIssue) {
            NewIssueSheet(store: store, repo: repo) { created in
                Task { await load() }
                onNavigate(.issue(repo: repo, number: created.number))
            }
        }
    }

    private func load() async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            issues = try await store.listIssues(repo: repo, openOnly: openOnly)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

struct NewIssueSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let repo: String
    let onCreated: (FfiIssue) -> Void

    @State private var isBusy = false
    @State private var errorMessage: String?

    private var titleKey: String { "nt:\(repo)" }
    private var bodyKey: String { "nb:\(repo)" }
    private var labelsKey: String { "nl:\(repo)" }

    var body: some View {
        let titleBinding = Binding(
            get: { store.draft(for: titleKey) },
            set: { store.setDraft($0, for: titleKey) }
        )
        let bodyBinding = Binding(
            get: { store.draft(for: bodyKey) },
            set: { store.setDraft($0, for: bodyKey) }
        )
        let labelsBinding = Binding(
            get: { store.draft(for: labelsKey) },
            set: { store.setDraft($0, for: labelsKey) }
        )

        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    TextField("Title", text: titleBinding)
                        .font(.system(size: 14, weight: .semibold))
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))

                    MarkdownComposerView(
                        text: bodyBinding,
                        placeholder: "description (markdown)",
                        isBusy: isBusy,
                        errorMessage: errorMessage,
                        minHeight: 140
                    ) {
                        EmptyView()
                    }

                    TextField("labels, comma separated", text: labelsBinding)
                        .font(.system(size: 13))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                        .padding(10)
                        .background(palette.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.edge, lineWidth: 1))
                }
                .padding(16)
            }
            .background(palette.bg)
            .navigationTitle("New Issue · \(repo)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        Task { await submit() }
                    }
                    .disabled(isBusy || store.draft(for: titleKey).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    private func submit() async {
        let title = store.draft(for: titleKey).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty else { return }
        let body = store.draft(for: bodyKey)
        let labels = parseProtectionList(text: store.draft(for: labelsKey))

        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        do {
            let created = try await store.createIssue(repo: repo, title: title, body: body, labels: labels)
            store.clearDraft(for: titleKey)
            store.clearDraft(for: bodyKey)
            store.clearDraft(for: labelsKey)
            onCreated(created)
            dismiss()
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}
