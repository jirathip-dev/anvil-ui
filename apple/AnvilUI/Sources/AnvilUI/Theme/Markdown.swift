import AnvilFFI
import SwiftUI

/// Where Markdown text belongs: what its links, commit names and images resolve against.
public struct MarkdownScope {
    var repo: String?
    var gitRef: String?
    /// Images load from this commit so a moving branch cannot change them.
    var commit: String?
    var commits = false
    var source = FfiMdSource.discussion
    var navigate: ((RepoRoute) -> Void)?
}

extension AnvilAppStore {
    /// Text outside any commit, such as an issue, follows the default branch.
    func markdownScope(repo: String, navigate: ((RepoRoute) -> Void)? = nil) -> MarkdownScope {
        let branch = repoInfo(named: repo)?.defaultBranch ?? ""
        return MarkdownScope(repo: repo, gitRef: branch.isEmpty ? nil : branch,
                             commits: capabilities.supportsBrowse, navigate: navigate)
    }

    /// Pull request text follows its branch, with images pinned to the head commit.
    func markdownScope(pr: FfiPullRequest, navigate: ((RepoRoute) -> Void)? = nil) -> MarkdownScope {
        MarkdownScope(repo: pr.repo, gitRef: pr.headBranch, commit: pr.headSha,
                      commits: capabilities.supportsBrowse, navigate: navigate)
    }
}

/// A native rendering of the shared, safe Markdown tree.
public struct MarkdownBlockView: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.openURL) private var openURL
    @Environment(AnvilAppStore.self) private var store: AnvilAppStore?
    @State private var drawn: [FfiMdImage: DrawnImage] = [:]
    @State private var connection: UInt64?
    @State private var width: CGFloat = 0
    public let text: String
    private let blocks: [FfiMdBlock]
    private let images: [FfiMdImage]
    private let navigate: ((RepoRoute) -> Void)?

    public init(_ text: String, scope: MarkdownScope, baseDir: String = "", knownDirs: [String] = []) {
        self.text = text
        navigate = scope.navigate
        blocks = markdownBlocks(text: text, context: FfiMdContext(
            repo: scope.repo, gitRef: scope.gitRef, commit: scope.commit, baseDir: baseDir,
            knownDirs: knownDirs, commitsEnabled: scope.commits, source: scope.source))
        var seen = Set<FfiMdImage>()
        images = blocks.flatMap(\.parts).compactMap(\.image).filter { seen.insert($0).inserted }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(blocks.indices, id: \.self) { index in
                block(blocks[index])
            }
        }
        // A minimum of zero takes the offered width, so an image drawn for a wider view cannot hold it open.
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .foregroundStyle(palette.fg)
        .tint(palette.link)
        .font(.subheadline)
        .textSelection(.enabled)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .task(id: ImageRequest(images: images, round: store?.imageRound)) { await loadImages() }
    }

    /// Missing images come first, so frequent refreshes cannot keep them waiting.
    private func loadImages() async {
        guard let store else { return }
        if connection != store.imageRound.connection {
            connection = store.imageRound.connection
            drawn.removeAll()
        }
        let missing = images.filter { drawn[$0] == nil }
        let movable = images.filter { drawn[$0] != nil && !imageIsPinned(image: $0) }
        for image in missing + movable {
            let picture = await store.drawImage(image)
            guard !Task.isCancelled else { return }
            drawn[image] = picture
        }
    }

    @ViewBuilder private func block(_ value: FfiMdBlock) -> some View {
        switch value {
        case let .heading(level, parts):
            inline(parts)
                .font(level == 1 ? .title2.bold() : level == 2 ? .title3.bold() : .headline)
                .accessibilityAddTraits(.isHeader)
        case let .paragraph(parts):
            inline(parts)
        case let .quote(parts):
            inline(parts, inset: 10).padding(.leading, 10)
                .overlay(alignment: .leading) { Rectangle().fill(palette.edge).frame(width: 3) }
        case let .codeBlock(lang, code):
            VStack(alignment: .leading, spacing: 4) {
                if !lang.isEmpty {
                    Text(lang).anvilMono(10, weight: .semibold).foregroundStyle(palette.mute)
                }
                ScrollView(.horizontal) {
                    Text(palette.source(code, path: lang))
                        .anvilMono(12)
                        .fixedSize(horizontal: true, vertical: false)
                }
                .sharpEdges()
            }
            .padding(10).frame(maxWidth: .infinity, alignment: .leading)
            .background(palette.card, in: RoundedRectangle(cornerRadius: 8))
        case let .list(ordered, items):
            VStack(alignment: .leading, spacing: 5) {
                ForEach(items.indices, id: \.self) { index in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        if let checked = items[index].checked {
                            Image(systemName: checked ? "checkmark.square" : "square")
                                .foregroundStyle(checked ? palette.green : palette.mute)
                                .accessibilityLabel(checked ? "Complete" : "Incomplete")
                        } else {
                            Text(ordered ? "\(index + 1)." : "•").foregroundStyle(palette.mute)
                        }
                        inline(items[index].parts, inset: 28)
                    }
                }
            }
        case let .table(headers, rows):
            ScrollView(.horizontal) {
                Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 8) {
                    cells(headers).fontWeight(.semibold)
                    Divider().gridCellUnsizedAxes(.horizontal)
                    ForEach(rows.indices, id: \.self) { index in cells(rows[index]) }
                }
            }
            .sharpEdges()
        case .rule:
            Divider().overlay(palette.line)
        }
    }

    private func cells(_ values: [[FfiMdSpan]]) -> some View {
        GridRow {
            ForEach(values.indices, id: \.self) { index in inline(values[index]) }
        }
    }

    @ViewBuilder private func inline(_ parts: [FfiMdSpan], inset: CGFloat = 0) -> some View {
        let chunks = chunks(parts)
        if chunks.count > 1 {
            InlineFlow {
                ForEach(chunks.indices, id: \.self) { index in chunk(chunks[index], inset: inset) }
            }
        } else {
            chunk(parts, inset: inset)
        }
    }

    private func picture(_ part: FfiMdSpan) -> DrawnImage? {
        part.image.flatMap { drawn[$0] }
    }

    private func chunks(_ parts: [FfiMdSpan]) -> [[FfiMdSpan]] {
        var out: [[FfiMdSpan]] = []
        var afterLink = true
        for part in parts {
            let link = part.target != nil && picture(part) != nil
            if link || afterLink { out.append([part]) } else { out[out.count - 1].append(part) }
            afterLink = link
        }
        return out
    }

    @ViewBuilder private func chunk(_ parts: [FfiMdSpan], inset: CGFloat) -> some View {
        if parts.count == 1, let target = parts[0].target, let picture = picture(parts[0]) {
            Button { open(target) } label: {
                picture.image(width: width - inset, label: parts[0].text)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(.isLink)
        } else {
            words(parts, inset: inset)
        }
    }

    private func open(_ target: FfiMdDestination) {
        if case let .external(url) = target {
            if let url = URL(string: url) { openURL(url) }
        } else if let route = target.route {
            navigate?(route)
        }
    }

    private func words(_ parts: [FfiMdSpan], inset: CGFloat) -> some View {
        var line: Text?
        var content = AttributedString()
        var targets: [URL: RepoRoute] = [:]
        for (index, part) in parts.enumerated() {
            if let picture = picture(part) {
                let height = picture.fitted(to: width - inset).height
                let image = Text(picture.image(width: width - inset, label: part.text))
                    .baselineOffset(height > 64 ? 0 : min(0, 6 - height / 2))
                line = Text("\(line ?? Text(verbatim: ""))\(Text(content))\(image)")
                content = AttributedString()
                continue
            }
            var span = AttributedString(part.text)
            var style: InlinePresentationIntent = []
            if part.bold { style.insert(.stronglyEmphasized) }
            if part.italic { style.insert(.emphasized) }
            if part.strike { style.insert(.strikethrough) }
            if part.code {
                style.insert(.code)
                span.font = .system(.footnote, design: .monospaced)
                span.foregroundColor = palette.cyan
                span.backgroundColor = palette.card
            }
            span.inlinePresentationIntent = style
            if case let .external(url) = part.target {
                span.link = URL(string: url)
            } else if navigate != nil, let route = part.target?.route,
                      let local = URL(string: "anvil-inline://route/\(index)") {
                span.link = local
                targets[local] = route
            }
            content += span
        }
        return (line.map { Text("\($0)\(Text(content))") } ?? Text(content))
            .fixedSize(horizontal: false, vertical: true)
            .environment(\.openURL, OpenURLAction { [targets] url in
                if let route = targets[url] {
                    navigate?(route)
                    return .handled
                }
                return .systemAction
            })
    }
}

private struct ImageRequest: Equatable {
    let images: [FfiMdImage]
    let round: ImageRound?
}

private extension FfiMdBlock {
    var parts: [FfiMdSpan] {
        switch self {
        case let .heading(_, parts), let .paragraph(parts), let .quote(parts): parts
        case let .list(_, items): items.flatMap(\.parts)
        case let .table(headers, rows): (headers + rows.flatMap { $0 }).flatMap { $0 }
        case .codeBlock, .rule: []
        }
    }
}

private extension FfiMdDestination {
    var route: RepoRoute? {
        switch self {
        case .external: nil
        case let .tree(repo, rest): .tree(repo: repo, refAndPath: rest)
        case let .blob(repo, rest, line): .blob(repo: repo, refAndPath: rest, highlightLine: line)
        case let .issue(repo, number): .issue(repo: repo, number: number)
        case let .commit(repo, sha): .commit(repo: repo, sha: sha)
        }
    }
}
