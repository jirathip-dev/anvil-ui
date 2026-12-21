import AnvilFFI
import SwiftUI

/// Inline comment support hooks passed into `DiffViewerView` for Pull Request files.
public struct DiffInlineCommentConfig {
    public let groupedByLineKey: [String: [FfiIssueComment]]
    public let canAdd: Bool
    public let draftKeyPrefix: String
    public let onPost: (FfiLineAnchor, String) async throws -> Void

    public init(
        comments: [FfiIssueComment],
        canAdd: Bool,
        draftKeyPrefix: String,
        onPost: @escaping (FfiLineAnchor, String) async throws -> Void
    ) {
        let groups = groupPrInlineComments(comments: comments)
        self.groupedByLineKey = Dictionary(uniqueKeysWithValues: groups.map { ($0.lineKey, $0.comments) })
        self.canAdd = canAdd
        self.draftKeyPrefix = draftKeyPrefix
        self.onPost = onPost
    }

    public static func lineKey(_ anchor: FfiLineAnchor) -> String {
        let side = anchor.side == .old ? "old" : "new"
        return "\(side):\(anchor.line):\(anchor.filePath)"
    }
}

/// Shared unified & split diff renderer for PR Files, Commit detail, and Compare.
/// Uses `AnvilFFI` (`buildSplitRows`, `anchorOfDiffLine`, `groupPrInlineComments`) for all diff domain logic.
public struct DiffViewerView: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.horizontalSizeClass) private var sizeClass

    let store: AnvilAppStore
    let files: [FfiDiffFile]
    let truncated: Bool
    let focusFile: String?
    let inlineConfig: DiffInlineCommentConfig?

    @State private var openOverrides: [String: Bool] = [:]
    @State private var activeAnchor: FfiLineAnchor?
    @State private var inlineBusy = false
    @State private var inlineError: String?

    public init(
        store: AnvilAppStore,
        files: [FfiDiffFile],
        truncated: Bool = false,
        focusFile: String? = nil,
        inlineConfig: DiffInlineCommentConfig? = nil
    ) {
        self.store = store
        self.files = files
        self.truncated = truncated
        self.focusFile = focusFile
        self.inlineConfig = inlineConfig
    }

    private var isWide: Bool {
        #if os(macOS)
        return true
        #else
        return sizeClass == .regular
        #endif
    }

    private var effectiveMode: AnvilDiffMode {
        isWide ? store.preferences.diffMode : .unified
    }

    private var totalAdditions: UInt64 {
        files.reduce(0) { $0 + $1.additions }
    }

    private var totalDeletions: UInt64 {
        files.reduce(0) { $0 + $1.deletions }
    }

    private func isFileOpen(_ file: FfiDiffFile) -> Bool {
        if let override = openOverrides[file.path] { return override }
        if focusFile == file.path { return true }
        return AnvilFormatter.diffLineCount(file) <= store.preferences.collapseLines
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if files.isEmpty {
                AnvilEmptyState("no changes")
            } else {
                HStack(spacing: 10) {
                    Text(AnvilFormatter.plural(files.count, "file"))
                        .foregroundStyle(palette.mute)
                    Text("+\(AnvilFormatter.count(totalAdditions))")
                        .foregroundStyle(palette.green)
                    Text("−\(AnvilFormatter.count(totalDeletions))")
                        .foregroundStyle(palette.red)
                    Spacer()
                    if isWide {
                        Picker("Diff Mode", selection: Binding(
                            get: { store.preferences.diffMode },
                            set: { mode in
                                Task { await store.updatePreferences { $0.diffMode = mode } }
                            }
                        )) {
                            ForEach(AnvilDiffMode.allCases) { mode in
                                Text(mode.label).tag(mode)
                            }
                        }
                        .pickerStyle(.segmented)
                        .frame(maxWidth: 180)
                    }
                }
                .anvilMono(12, weight: .semibold)

                if truncated {
                    Text("diff truncated by the server")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(palette.amber)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .anvilCard(palette, highlighted: palette.amber.opacity(0.6))
                }

                ForEach(files, id: \.path) { file in
                    diffFileSection(file)
                }
            }
        }
    }

    private func fileTitle(_ file: FfiDiffFile) -> String {
        if (file.status == .renamed || file.status == .copied),
           let oldPath = file.oldPath, let newPath = file.newPath, oldPath != newPath
        {
            return "\(oldPath) → \(newPath)"
        }
        return file.path
    }

    private func statusLabel(_ status: FfiDiffFileStatus) -> String? {
        switch status {
        case .added: "added"
        case .deleted: "deleted"
        case .renamed: "renamed"
        case .copied: "copied"
        case .mode: "mode"
        case .modified: nil
        }
    }

    private func emptyMeta(_ file: FfiDiffFile) -> String {
        if file.binary { return "binary file" }
        switch file.status {
        case .mode: return "mode \(file.oldMode ?? "") → \(file.newMode ?? "")"
        case .renamed: return "renamed without changes"
        case .added: return "empty file added"
        case .deleted: return "empty file deleted"
        case .copied, .modified: return "no changes"
        }
    }

    private func inlineCommentCount(for file: FfiDiffFile) -> Int {
        guard let inlineConfig else { return 0 }
        return inlineConfig.groupedByLineKey.values.reduce(0) { acc, list in
            acc + (list.first?.filePath == file.path ? list.count : 0)
        }
    }

    @ViewBuilder
    private func diffFileSection(_ file: FfiDiffFile) -> some View {
        let linesCount = AnvilFormatter.diffLineCount(file)
        let expanded = isFileOpen(file)
        let commentCount = inlineCommentCount(for: file)

        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Text(fileTitle(file))
                    .anvilMono(12, weight: .bold)
                    .foregroundStyle(palette.fg)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)

                if let st = statusLabel(file.status) {
                    StatePill(st, tone: file.status == .added ? .ok : (file.status == .deleted ? .bad : .neutral))
                }

                if commentCount > 0 {
                    Text(AnvilFormatter.plural(commentCount, "comment"))
                        .anvilMono(11)
                        .foregroundStyle(palette.mute)
                }

                Text("+\(file.additions)")
                    .anvilMono(11, weight: .semibold)
                    .foregroundStyle(palette.green)
                Text("−\(file.deletions)")
                    .anvilMono(11, weight: .semibold)
                    .foregroundStyle(palette.red)

                if linesCount > 0 {
                    Button(expanded ? "Hide" : "Show \(AnvilFormatter.count(linesCount))") {
                        openOverrides[file.path] = !expanded
                    }
                    .anvilMono(11, weight: .semibold)
                    .buttonStyle(.bordered)
                }
            }
            .padding(10)
            .background(palette.card)

            Divider().overlay(palette.line)

            if linesCount == 0 {
                Text(emptyMeta(file))
                    .anvilMono(12)
                    .foregroundStyle(palette.mute)
                    .padding(10)
            } else if expanded {
                if effectiveMode == .split {
                    splitFileBody(file)
                } else {
                    unifiedFileBody(file)
                }
                strayCommentsView(for: file)
            }
        }
        .background(palette.bg, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.line, lineWidth: 1)
        )
    }

    private func unifiedFileBody(_ file: FfiDiffFile) -> some View {
        ScrollView(.horizontal, showsIndicators: true) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(file.hunks.enumerated()), id: \.offset) { _, hunk in
                    hunkHeaderRow(hunk.header)
                    ForEach(Array(hunk.lines.enumerated()), id: \.offset) { _, line in
                        if line.kind == .noNewline {
                            noNewlineRow(line.text)
                        } else {
                            let anchor = anchorOfDiffLine(path: file.path, line: line)
                            unifiedLineRow(line: line, anchor: anchor)
                            if let anchor {
                                inlineSlot(for: anchor)
                            }
                        }
                    }
                }
            }
        }
    }

    private func splitFileBody(_ file: FfiDiffFile) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Array(file.hunks.enumerated()), id: \.offset) { _, hunk in
                hunkHeaderRow(hunk.header)
                let rows = buildSplitRows(hunk: hunk)
                ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                    if let meta = row.meta {
                        noNewlineRow(meta)
                    } else {
                        let leftAnchor = row.left.flatMap { anchorOfDiffLine(path: file.path, line: $0) }
                        let rightAnchor = row.right.flatMap { anchorOfDiffLine(path: file.path, line: $0) }
                        HStack(spacing: 0) {
                            splitHalf(line: row.left, isLeft: true, anchor: leftAnchor)
                            Divider().overlay(palette.line)
                            splitHalf(line: row.right, isLeft: false, anchor: rightAnchor)
                        }
                        if row.left == row.right, let rightAnchor {
                            inlineSlot(for: rightAnchor)
                        } else {
                            if let leftAnchor { inlineSlot(for: leftAnchor) }
                            if let rightAnchor { inlineSlot(for: rightAnchor) }
                        }
                    }
                }
            }
        }
    }

    private func hunkHeaderRow(_ header: String) -> some View {
        Text(header)
            .anvilMono(11)
            .foregroundStyle(palette.cyan)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(palette.card)
    }

    private func noNewlineRow(_ text: String) -> some View {
        Text(text)
            .anvilMono(11)
            .foregroundStyle(palette.mute)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 10)
            .padding(.vertical, 3)
    }

    private func unifiedLineRow(line: FfiDiffLine, anchor: FfiLineAnchor?) -> some View {
        HStack(alignment: .top, spacing: 6) {
            if let inlineConfig, inlineConfig.canAdd, let anchor {
                Button {
                    activeAnchor = (activeAnchor == anchor) ? nil : anchor
                    inlineError = nil
                } label: {
                    Image(systemName: "plus.circle")
                        .font(.system(size: 11))
                        .foregroundStyle(palette.link)
                }
                .buttonStyle(.plain)
                .frame(width: 16)
            }
            Text(line.oldLine.map(String.init) ?? "")
                .anvilMono(11)
                .foregroundStyle(palette.mute)
                .frame(minWidth: 32, alignment: .trailing)
            Text(line.newLine.map(String.init) ?? "")
                .anvilMono(11)
                .foregroundStyle(palette.mute)
                .frame(minWidth: 32, alignment: .trailing)
            Text(sign(for: line.kind))
                .anvilMono(12, weight: .bold)
                .foregroundStyle(signColor(for: line.kind))
                .frame(width: 12)
            diffLineText(line)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 2)
        .background(rowBackground(for: line.kind))
    }

    private func splitHalf(line: FfiDiffLine?, isLeft: Bool, anchor: FfiLineAnchor?) -> some View {
        HStack(alignment: .top, spacing: 6) {
            if let line {
                let showPlus = (inlineConfig?.canAdd ?? false) && !(isLeft && line.kind == .context)
                if showPlus, let anchor {
                    Button {
                        activeAnchor = (activeAnchor == anchor) ? nil : anchor
                        inlineError = nil
                    } label: {
                        Image(systemName: "plus.circle")
                            .font(.system(size: 11))
                            .foregroundStyle(palette.link)
                    }
                    .buttonStyle(.plain)
                    .frame(width: 16)
                }
                Text((isLeft ? line.oldLine : line.newLine).map(String.init) ?? "")
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
                    .frame(minWidth: 32, alignment: .trailing)
                diffLineText(line)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Spacer()
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(line.map { rowBackground(for: $0.kind) } ?? palette.card.opacity(0.45))
    }

    private func diffLineText(_ line: FfiDiffLine) -> some View {
        let attributed: AttributedString = {
            guard let span = line.emphasis,
                  span.start < span.end,
                  let startIdx = line.text.index(line.text.startIndex, offsetBy: Int(span.start), limitedBy: line.text.endIndex),
                  let endIdx = line.text.index(line.text.startIndex, offsetBy: Int(span.end), limitedBy: line.text.endIndex)
            else {
                return AttributedString(line.text.isEmpty ? " " : line.text)
            }
            var out = AttributedString(String(line.text[..<startIdx]))
            var mid = AttributedString(String(line.text[startIdx..<endIdx]))
            mid.backgroundColor = line.kind == .add ? palette.addEmphasis : palette.delEmphasis
            out += mid
            out += AttributedString(String(line.text[endIdx...]))
            return out
        }()
        return Text(attributed)
            .anvilMono(12)
            .foregroundStyle(palette.fg)
            .textSelection(.enabled)
    }

    @ViewBuilder
    private func inlineSlot(for anchor: FfiLineAnchor) -> some View {
        if let inlineConfig {
            let key = DiffInlineCommentConfig.lineKey(anchor)
            let thread = inlineConfig.groupedByLineKey[key] ?? []
            if !thread.isEmpty {
                inlineThreadView(comments: thread, showLocation: false)
            }
            if activeAnchor == anchor {
                inlineComposerView(anchor: anchor, config: inlineConfig)
            }
        }
    }

    private func inlineThreadView(comments: [FfiIssueComment], showLocation: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(comments, id: \.id) { comment in
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Text(comment.author)
                            .anvilMono(12, weight: .bold)
                            .foregroundStyle(palette.fg)
                        if showLocation, let side = comment.side, let line = comment.line {
                            Text("on \(side) line \(line)")
                                .font(.system(size: 11))
                                .foregroundStyle(palette.mute)
                        }
                        Text("· \(AnvilFormatter.ago(comment.createdAt))")
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                    }
                    MarkdownBlockView(comment.body)
                }
                .anvilCard(palette)
            }
        }
        .padding(8)
        .background(palette.card.opacity(0.6))
    }

    private func inlineComposerView(anchor: FfiLineAnchor, config: DiffInlineCommentConfig) -> some View {
        let draftKey = "\(config.draftKeyPrefix):\(DiffInlineCommentConfig.lineKey(anchor))"
        let binding = Binding(
            get: { store.draft(for: draftKey) },
            set: { store.setDraft($0, for: draftKey) }
        )
        return MarkdownComposerView(
            text: binding,
            placeholder: "comment on \(anchor.filePath):\(anchor.line)",
            isBusy: inlineBusy,
            errorMessage: inlineError,
            minHeight: 72
        ) {
            Button("Cancel") {
                activeAnchor = nil
                inlineError = nil
            }
            .anvilMono(12)
            .buttonStyle(.bordered)
            .disabled(inlineBusy)

            Button("Comment") {
                Task { await submitInline(anchor: anchor, draftKey: draftKey, config: config) }
            }
            .anvilMono(12, weight: .semibold)
            .buttonStyle(.borderedProminent)
            .disabled(inlineBusy || store.draft(for: draftKey).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .padding(8)
    }

    private func submitInline(anchor: FfiLineAnchor, draftKey: String, config: DiffInlineCommentConfig) async {
        let body = store.draft(for: draftKey).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }
        inlineBusy = true
        inlineError = nil
        defer { inlineBusy = false }
        do {
            try await config.onPost(anchor, body)
            store.clearDraft(for: draftKey)
            activeAnchor = nil
        } catch {
            inlineError = AnvilFormatter.errorMessage(error)
        }
    }

    @ViewBuilder
    private func strayCommentsView(for file: FfiDiffFile) -> some View {
        if let inlineConfig {
            let visibleKeys: Set<String> = Set(file.hunks.flatMap { hunk in
                hunk.lines.compactMap { line in
                    anchorOfDiffLine(path: file.path, line: line).map(DiffInlineCommentConfig.lineKey)
                }
            })
            let stray = inlineConfig.groupedByLineKey
                .filter { !visibleKeys.contains($0.key) && $0.value.first?.filePath == file.path }
                .flatMap(\.value)
                .sorted { $0.createdAt < $1.createdAt || ($0.createdAt == $1.createdAt && $0.id < $1.id) }
            if !stray.isEmpty {
                inlineThreadView(comments: stray, showLocation: true)
            }
        }
    }

    private func sign(for kind: FfiDiffLineKind) -> String {
        switch kind {
        case .add: "+"
        case .del: "−"
        case .context, .noNewline: " "
        }
    }

    private func signColor(for kind: FfiDiffLineKind) -> Color {
        switch kind {
        case .add: palette.green
        case .del: palette.red
        case .context, .noNewline: palette.mute
        }
    }

    private func rowBackground(for kind: FfiDiffLineKind) -> Color {
        switch kind {
        case .add: palette.addBackground
        case .del: palette.delBackground
        case .context, .noNewline: .clear
        }
    }
}
