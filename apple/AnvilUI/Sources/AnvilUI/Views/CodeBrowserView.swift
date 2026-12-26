import AnvilFFI
import SwiftUI

/// Directory tree browser matching `renderTree` in `dist/@/views/code.js`.
public struct CodeTreeView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let refAndPath: String?
    let onNavigate: (RepoRoute) -> Void

    @State private var tree: FfiTree?
    @State private var isLoading = false
    @State private var errorMessage: String?

    public init(
        store: AnvilAppStore,
        repo: String,
        refAndPath: String? = nil,
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.refAndPath = refAndPath
        self.onNavigate = onNavigate
    }

    private var effectiveRefAndPath: String? {
        if let refAndPath, !refAndPath.isEmpty { return refAndPath }
        return store.repoInfo(named: repo)?.defaultBranch
    }

    private var sortedEntries: [FfiTreeEntry] {
        guard let entries = tree?.entries else { return [] }
        return entries.sorted { a, b in
            let aDir = a.kind == "tree" ? 0 : 1
            let bDir = b.kind == "tree" ? 0 : 1
            if aDir != bDir { return aDir < bDir }
            return a.name.localizedCompare(b.name) == .orderedAscending
        }
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                if !store.capabilities.supportsBrowse {
                    AnvilEmptyState("code not available on this server")
                } else if isLoading && tree == nil {
                    AnvilLoadingView("loading tree…")
                } else if let errorMessage {
                    AnvilErrorBanner(errorMessage) {
                        Task { await load() }
                    }
                } else if let tree {
                    HStack(spacing: 8) {
                        BranchPickerMenu(
                            currentRef: tree.gitRef,
                            branches: store.repoInfo(named: repo)?.branches ?? [tree.gitRef]
                        ) { newRef in
                            let next = tree.path.isEmpty ? newRef : "\(newRef)/\(tree.path)"
                            onNavigate(.tree(repo: repo, refAndPath: next))
                        }

                        Text(AnvilFormatter.shortSha(tree.commit))
                            .anvilMono(12)
                            .foregroundStyle(palette.cyan)

                        Spacer()

                        Button {
                            onNavigate(.commits(repo: repo, gitRef: tree.gitRef))
                        } label: {
                            Label("Log", systemImage: "clock.arrow.circlepath")
                                .font(.system(size: 12, weight: .semibold))
                        }
                        .buttonStyle(.soft)
                    }

                    PathBreadcrumbsView(repo: repo, gitRef: tree.gitRef, path: tree.path, leafIsFile: false, onNavigate: onNavigate)

                    if sortedEntries.isEmpty {
                        AnvilEmptyState("empty directory")
                    } else {
                        VStack(spacing: 0) {
                            ForEach(sortedEntries, id: \.path) { entry in
                                treeEntryRow(tree: tree, entry: entry)
                                if entry.path != sortedEntries.last?.path {
                                    Divider().overlay(palette.line)
                                }
                            }
                        }
                        .anvilRows()
                    }

                    if let readme = tree.readme {
                        VStack(alignment: .leading, spacing: 8) {
                            Text(readme.name)
                                .anvilMono(11, weight: .semibold)
                                .foregroundStyle(palette.mute)
                            Divider().overlay(palette.line)
                            MarkdownBlockView(readme.content,
                                              scope: MarkdownScope(repo: repo, gitRef: tree.gitRef, commit: tree.commit,
                                                                   commits: true, source: .file, navigate: onNavigate),
                                              baseDir: (readme.path as NSString).deletingLastPathComponent,
                                              knownDirs: sortedEntries.filter { $0.kind == "tree" }.map(\.path))
                        }
                        .anvilCard(palette)
                    }
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable { await load() }
        .liveLoad(store, id: "\(repo):\(effectiveRefAndPath ?? ""):\(store.capabilities.supportsBrowse)",
                  load: load, refresh: refresh)
    }

    @ViewBuilder
    private func treeEntryRow(tree: FfiTree, entry: FfiTreeEntry) -> some View {
        let isDir = entry.kind == "tree"
        let isCommit = entry.kind == "commit"
        let content = HStack(spacing: 8) {
            Image(systemName: isDir ? "folder.fill" : (isCommit ? "shippingbox" : "doc.text"))
                .font(.system(size: 13))
                .foregroundStyle(isDir ? palette.cyan : palette.mute)
            Text(isDir ? "\(entry.name)/" : entry.name)
                .anvilMono(13, weight: isDir ? .semibold : .regular)
                .foregroundStyle(palette.fg)
                .lineLimit(1)
            Spacer()
            if entry.kind == "blob", let sz = entry.size {
                Text(AnvilFormatter.byteSize(sz))
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
            } else if isCommit {
                Text(AnvilFormatter.shortSha(entry.sha))
                    .anvilMono(11)
                    .foregroundStyle(palette.cyan)
            }
        }
        .padding(.vertical, 9)
        .contentShape(Rectangle())

        if isCommit {
            content
        } else {
            Button {
                let target = "\(tree.gitRef)/\(entry.path)"
                if isDir {
                    onNavigate(.tree(repo: repo, refAndPath: target))
                } else {
                    onNavigate(.blob(repo: repo, refAndPath: target, highlightLine: nil))
                }
            } label: {
                content
            }
            .buttonStyle(.plain)
        }
    }

    private func refresh() async {
        if errorMessage == nil, let tree,
           await !store.hasMoved(repo: repo, gitRef: tree.gitRef, commit: tree.commit) { return }
        await load()
    }

    private func load() async {
        guard store.capabilities.supportsBrowse, let target = effectiveRefAndPath else { return }
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            let loaded = try await store.getTree(repo: repo, refAndPath: target)
            guard target == effectiveRefAndPath else { return }
            tree = loaded
        } catch {
            guard target == effectiveRefAndPath else { return }
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

/// File blob viewer matching `renderBlob` in `dist/@/views/code.js`.
public struct CodeBlobView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let refAndPath: String
    let highlightLine: UInt64?
    let onNavigate: (RepoRoute) -> Void

    @State private var blob: FfiBlob?
    @State private var showSource = false
    @State private var isLoading = false
    @State private var errorMessage: String?

    public init(
        store: AnvilAppStore,
        repo: String,
        refAndPath: String,
        highlightLine: UInt64? = nil,
        onNavigate: @escaping (RepoRoute) -> Void
    ) {
        self.store = store
        self.repo = repo
        self.refAndPath = refAndPath
        self.highlightLine = highlightLine
        self.onNavigate = onNavigate
    }

    public var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    if !store.capabilities.supportsBrowse {
                        AnvilEmptyState("code not available on this server")
                    } else if isLoading && blob == nil {
                        AnvilLoadingView("loading file…")
                    } else if let errorMessage {
                        AnvilErrorBanner(errorMessage) {
                            Task { await load() }
                        }
                    } else if let blob {
                        let isMarkdown = AnvilFormatter.isMarkdownFile(blob.name)
                        let rendered = isMarkdown && !showSource && !blob.binary

                        HStack(spacing: 8) {
                            BranchPickerMenu(
                                currentRef: blob.gitRef,
                                branches: store.repoInfo(named: repo)?.branches ?? [blob.gitRef]
                            ) { newRef in
                                onNavigate(.blob(repo: repo, refAndPath: "\(newRef)/\(blob.path)", highlightLine: nil))
                            }

                            Text(
                                (blob.lines.map { "\(AnvilFormatter.count($0)) lines · " } ?? "")
                                    + AnvilFormatter.byteSize(blob.size)
                            )
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)

                            Spacer()

                            if isMarkdown && !blob.binary {
                                Button(rendered ? "Source" : "Rendered") {
                                    showSource.toggle()
                                }
                                .anvilMono(12, weight: .semibold)
                                .buttonStyle(.soft)
                            }
                        }

                        PathBreadcrumbsView(repo: repo, gitRef: blob.gitRef, path: blob.path, leafIsFile: true, onNavigate: onNavigate)

                        if blob.binary {
                            AnvilEmptyState("binary file · \(AnvilFormatter.byteSize(blob.size))")
                        } else if blob.tooLarge || blob.content == nil {
                            AnvilEmptyState("file too large to show · \(AnvilFormatter.byteSize(blob.size))")
                        } else if rendered, let content = blob.content {
                            MarkdownBlockView(content,
                                              scope: MarkdownScope(repo: repo, gitRef: blob.gitRef, commit: blob.commit,
                                                                   commits: true, source: .file, navigate: onNavigate),
                                              baseDir: (blob.path as NSString).deletingLastPathComponent)
                                .anvilCard(palette)
                        } else if let content = blob.content {
                            let trimmed = content.hasSuffix("\n") ? String(content.dropLast()) : content
                            let lines = trimmed.split(separator: "\n", omittingEmptySubsequences: false)
                            ScrollView(.horizontal, showsIndicators: true) {
                                LazyVStack(alignment: .leading, spacing: 0) {
                                    ForEach(Array(lines.enumerated()), id: \.offset) { idx, rawLine in
                                        let lineNo = UInt64(idx + 1)
                                        let clean = rawLine.hasSuffix("\r") ? String(rawLine.dropLast()) : String(rawLine)
                                        let highlighted = highlightLine == lineNo
                                        HStack(alignment: .top, spacing: 10) {
                                            Text("\(lineNo)")
                                                .anvilMono(11)
                                                .foregroundStyle(highlighted ? palette.fg : palette.mute)
                                                .frame(minWidth: 40, alignment: .trailing)
                                            Text(palette.source(clean, path: blob.path))
                                                .anvilMono(12)
                                                .foregroundStyle(palette.fg)
                                                .textSelection(.enabled)
                                                .frame(maxWidth: .infinity, alignment: .leading)
                                        }
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 2)
                                        .background(highlighted ? palette.hit : Color.clear)
                                        .id(lineNo)
                                    }
                                }
                            }
                            .sharpEdges()
                            .sourceCard(palette)
                        }
                    }
                }
                .padding(16)
            }
            .background(palette.bg)
            .navigationTitle(blob?.name ?? "File")
            .onChange(of: blob?.sha) { before, _ in
                if before == nil, let highlightLine {
                    proxy.scrollTo(highlightLine, anchor: .center)
                }
            }
        }
        .liveLoad(store, id: "\(repo):\(refAndPath):\(store.capabilities.supportsBrowse)",
                  load: load, refresh: refresh)
    }

    private func refresh() async {
        if errorMessage == nil, let blob,
           await !store.hasMoved(repo: repo, gitRef: blob.gitRef, commit: blob.commit) { return }
        await load()
    }

    private func load() async {
        guard store.capabilities.supportsBrowse else { return }
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            blob = try await store.getBlob(repo: repo, refAndPath: refAndPath)
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

struct PathBreadcrumbsView: View {
    @Environment(\.anvilPalette) private var palette
    let repo: String
    let gitRef: String
    let path: String
    let leafIsFile: Bool
    let onNavigate: (RepoRoute) -> Void

    var body: some View {
        let segments = path.isEmpty ? [] : path.split(separator: "/").map(String.init)
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                Button {
                    onNavigate(.tree(repo: repo, refAndPath: gitRef))
                } label: {
                    Text(repo)
                        .anvilMono(12, weight: .bold)
                        .foregroundStyle(palette.link)
                }
                .buttonStyle(.plain)

                ForEach(Array(segments.enumerated()), id: \.offset) { idx, seg in
                    Text("/")
                        .anvilMono(12)
                        .foregroundStyle(palette.mute)
                    let isLast = idx == segments.count - 1
                    if isLast {
                        Text(seg + (leafIsFile ? "" : "/"))
                            .anvilMono(12, weight: .bold)
                            .foregroundStyle(palette.fg)
                    } else {
                        let prefix = segments[0...idx].joined(separator: "/")
                        Button {
                            onNavigate(.tree(repo: repo, refAndPath: "\(gitRef)/\(prefix)"))
                        } label: {
                            Text(seg)
                                .anvilMono(12)
                                .foregroundStyle(palette.link)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .sharpEdges()
    }
}
