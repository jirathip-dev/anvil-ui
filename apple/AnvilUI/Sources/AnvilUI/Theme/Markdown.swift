import AnvilFFI
import SwiftUI

/// A native rendering of the shared, safe Markdown tree.
public struct MarkdownBlockView: View {
    @Environment(\.anvilPalette) private var palette
    public let text: String
    private let blocks: [FfiMdBlock]
    private let navigate: ((RepoRoute) -> Void)?

    public init(_ text: String, repo: String? = nil, gitRef: String? = nil,
                baseDir: String = "", knownDirs: [String] = [], commits: Bool = false,
                navigate: ((RepoRoute) -> Void)? = nil) {
        self.text = text
        self.navigate = navigate
        blocks = markdownBlocks(text: text, repo: repo, gitRef: gitRef,
                                baseDir: baseDir, knownDirs: knownDirs, commitsEnabled: commits)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(blocks.indices, id: \.self) { index in
                block(blocks[index])
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .foregroundStyle(palette.fg)
        .tint(palette.link)
        .font(.subheadline)
        .textSelection(.enabled)
    }

    @ViewBuilder private func block(_ value: FfiMdBlock) -> some View {
        switch value {
        case let .heading(level, parts):
            inline(parts)
                .font(level == 1 ? .title3.bold() : .headline)
                .accessibilityAddTraits(.isHeader)
        case let .paragraph(parts):
            inline(parts)
        case let .quote(parts):
            inline(parts).padding(.leading, 10)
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
            }
            .padding(10).frame(maxWidth: .infinity, alignment: .leading)
            .background(palette.bg, in: RoundedRectangle(cornerRadius: 8))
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
                        inline(items[index].parts)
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
        case .rule:
            Divider().overlay(palette.line)
        }
    }

    private func cells(_ values: [[FfiMdSpan]]) -> some View {
        GridRow {
            ForEach(values.indices, id: \.self) { index in inline(values[index]) }
        }
    }

    private func inline(_ parts: [FfiMdSpan]) -> some View {
        var content = AttributedString()
        var targets: [URL: RepoRoute] = [:]
        for (index, part) in parts.enumerated() {
            var span: AttributedString
            switch part {
            case let .text(value): span = AttributedString(value)
            case let .bold(value):
                span = AttributedString(value)
                span.inlinePresentationIntent = .stronglyEmphasized
            case let .italic(value):
                span = AttributedString(value)
                span.inlinePresentationIntent = .emphasized
            case let .strike(value):
                span = AttributedString(value)
                span.strikethroughStyle = .single
            case let .code(value):
                span = AttributedString(value)
                span.font = .system(.footnote, design: .monospaced)
                span.foregroundColor = palette.cyan
            case let .link(label, destination):
                span = AttributedString(label)
                if case let .external(url) = destination {
                    span.link = URL(string: url)
                } else if navigate != nil, let route = destination?.route,
                          let local = URL(string: "anvil-inline://route/\(index)") {
                    span.link = local
                    targets[local] = route
                }
            }
            content += span
        }
        return Text(content)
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
