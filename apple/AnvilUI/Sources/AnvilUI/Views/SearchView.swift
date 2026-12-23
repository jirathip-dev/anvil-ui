import AnvilFFI
import SwiftUI

/// Code & file search (repo-scoped or cross-repo), matching `dist/@/views/search.js`.
public struct SearchView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String?
    let onNavigate: (RepoRoute) -> Void

    @State private var query: String
    @State private var fileHits: [FfiFileHit] = []
    @State private var lineMatches: [FfiLineMatch] = []
    @State private var truncated = false
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var notAvailable = false

    public init(
        store: AnvilAppStore,
        repo: String?,
        initialQuery: String = "",
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.onNavigate = onNavigate
        self._query = State(initialValue: initialQuery)
    }

    private struct GroupedMatches: Identifiable {
        let id: String
        let repo: String
        let path: String
        let lines: [FfiLineMatch]
    }

    private var groupedMatches: [GroupedMatches] {
        var order: [String] = []
        var map: [String: [FfiLineMatch]] = [:]
        for match in lineMatches {
            let key = "\(match.repo)\u{0000}\(match.path)"
            if map[key] == nil { order.append(key) }
            map[key, default: []].append(match)
        }
        return order.compactMap { key in
            guard let items = map[key], let first = items.first else { return nil }
            return GroupedMatches(id: key, repo: first.repo, path: first.path, lines: items)
        }
    }

    private func defaultRef(for repoName: String) -> String {
        store.repoInfo(named: repoName)?.defaultBranch ?? "HEAD"
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                if !store.capabilities.supportsBrowse {
                    AnvilEmptyState("search not available on this server")
                } else {
                    FilterFieldBar(text: $query, placeholder: "search \(repo ?? "all repos")")

                    let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
                    if trimmed.isEmpty {
                        AnvilEmptyState("type to search files and code")
                    } else if isLoading {
                        AnvilLoadingView("searching…")
                    } else if notAvailable {
                        AnvilEmptyState("search not available on this server")
                    } else if let errorMessage {
                        AnvilErrorBanner(errorMessage) {
                            Task { await performSearch(trimmed) }
                        }
                    } else if fileHits.isEmpty && lineMatches.isEmpty {
                        AnvilEmptyState("no matches")
                    } else {
                        let total = fileHits.count + lineMatches.count
                        Text("\(AnvilFormatter.count(total)) results\(truncated ? " (truncated)" : "")")
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)

                        if !fileHits.isEmpty {
                            sectionHeader("files")
                            VStack(spacing: 0) {
                                ForEach(Array(fileHits.enumerated()), id: \.offset) { idx, hit in
                                    Button {
                                        let ref = defaultRef(for: hit.repo)
                                        onNavigate(.blob(repo: hit.repo, refAndPath: "\(ref)/\(hit.path)", highlightLine: nil))
                                    } label: {
                                        HStack(spacing: 6) {
                                            if repo == nil {
                                                Text("\(hit.repo) /")
                                                    .anvilMono(12)
                                                    .foregroundStyle(palette.mute)
                                            }
                                            HighlightedText(hit.path, query: trimmed, fontSize: 12)
                                                .lineLimit(1)
                                            Spacer()
                                        }
                                        .padding(.vertical, 8)
                                        .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)

                                    if idx < fileHits.count - 1 {
                                        Divider().overlay(palette.line)
                                    }
                                }
                            }
                            .anvilCard(palette)
                        }

                        if !groupedMatches.isEmpty {
                            sectionHeader("code")
                            ForEach(groupedMatches) { group in
                                VStack(alignment: .leading, spacing: 0) {
                                    HStack(spacing: 4) {
                                        if repo == nil {
                                            Text("\(group.repo) /")
                                                .foregroundStyle(palette.mute)
                                        }
                                        Text(group.path)
                                            .fontWeight(.semibold)
                                            .foregroundStyle(palette.fg)
                                    }
                                    .anvilMono(12)
                                    .padding(.bottom, 6)

                                    Divider().overlay(palette.line)

                                    ForEach(Array(group.lines.enumerated()), id: \.offset) { idx, item in
                                        Button {
                                            let ref = defaultRef(for: group.repo)
                                            onNavigate(.blob(repo: group.repo, refAndPath: "\(ref)/\(group.path)", highlightLine: item.line))
                                        } label: {
                                            HStack(alignment: .top, spacing: 8) {
                                                Text("\(item.line)")
                                                    .anvilMono(11)
                                                    .foregroundStyle(palette.mute)
                                                    .frame(minWidth: 36, alignment: .trailing)
                                                HighlightedText(item.text, query: trimmed, fontSize: 12)
                                                    .frame(maxWidth: .infinity, alignment: .leading)
                                                    .lineLimit(2)
                                            }
                                            .padding(.vertical, 6)
                                            .contentShape(Rectangle())
                                        }
                                        .buttonStyle(.plain)

                                        if idx < group.lines.count - 1 {
                                            Divider().overlay(palette.line)
                                        }
                                    }
                                }
                                .anvilCard(palette)
                            }
                        }
                    }
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .navigationTitle(repo.map { "Search \($0)" } ?? "Search")
        .task(id: "\(store.capabilities.supportsBrowse):\(query)") {
            let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, store.capabilities.supportsBrowse else {
                fileHits = []
                lineMatches = []
                errorMessage = nil
                notAvailable = false
                return
            }
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            await performSearch(trimmed)
        }
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title.uppercased())
            .anvilMono(11, weight: .bold)
            .foregroundStyle(palette.mute)
    }

    private func performSearch(_ trimmed: String) async {
        isLoading = true
        errorMessage = nil
        notAvailable = false
        defer { isLoading = false }
        do {
            if let repo {
                let res = try await store.searchRepo(repo: repo, query: trimmed)
                fileHits = res.files
                lineMatches = res.matches
                truncated = res.truncated
            } else {
                let res = try await store.searchAll(query: trimmed)
                fileHits = res.files
                lineMatches = res.matches
                truncated = res.truncated
            }
        } catch {
            if AnvilFormatter.isHttpNotFound(error) {
                notAvailable = true
            } else {
                errorMessage = AnvilFormatter.errorMessage(error)
            }
        }
    }
}
