import AnvilFFI
import SwiftUI

/// Header live connection indicator matching `dist/@/views/shell.js`.
public struct LiveStatusDot: View {
    @Environment(\.anvilPalette) private var palette
    public let state: FfiConnectionState

    public init(state: FfiConnectionState) {
        self.state = state
    }

    private var color: Color {
        switch state {
        case .live: palette.green
        case .reconnecting: palette.amber
        case .offline: palette.red
        case .off: palette.mute
        }
    }

    public var label: String {
        switch state {
        case .live: "Live"
        case .reconnecting: "Reconnecting"
        case .offline: "Offline"
        case .off: "Paused"
        }
    }

    public var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 8, height: 8)
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(color)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .accessibilityLabel("Connection \(label)")
    }
}

/// Bordered state/check pill matching `.tag` in `app.css`.
public struct StatePill: View {
    @Environment(\.anvilPalette) private var palette
    public let text: String
    public let tone: Tone

    public enum Tone: Sendable {
        case open, merged, closed, ok, warn, bad, neutral, cyan
    }

    public init(_ text: String, tone: Tone = .neutral) {
        self.text = text
        self.tone = tone
    }

    public static func forState(_ state: String) -> StatePill {
        switch state.lowercased() {
        case "open": StatePill(state, tone: .open)
        case "merged": StatePill(state, tone: .merged)
        case "closed": StatePill(state, tone: .closed)
        default: StatePill(state, tone: .neutral)
        }
    }

    public static func forCheckState(_ state: String) -> StatePill {
        switch classifyCheck(state: state) {
        case .ok: StatePill(state, tone: .ok)
        case .warn: StatePill(state, tone: .warn)
        case .bad: StatePill(state, tone: .bad)
        case .other: StatePill(state, tone: .neutral)
        }
    }

    private var tint: Color {
        switch tone {
        case .open, .ok: palette.green
        case .merged: palette.purple
        case .warn: palette.amber
        case .bad: palette.red
        case .cyan: palette.cyan
        case .closed, .neutral: palette.mute
        }
    }

    public var body: some View {
        Text(text)
            .anvilMono(11, weight: .semibold)
            .foregroundStyle(tint)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(tint.opacity(0.10), in: RoundedRectangle(cornerRadius: 4, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .strokeBorder(tint.opacity(0.65), lineWidth: 1)
            )
    }
}

/// Compact check status dots matching `dist/@/views/prs.js` `checkDots()`.
public struct CheckDotsView: View {
    @Environment(\.anvilPalette) private var palette
    public let summary: FfiCheckSummary

    public init(summary: FfiCheckSummary) {
        self.summary = summary
    }

    public init(runs: [FfiCheckRun]) {
        self.summary = summarizeCheckRuns(runs: runs)
    }

    public var body: some View {
        if summary.total > 0 {
            HStack(spacing: 2) {
                if summary.ok > 0 {
                    Text(String(repeating: "●", count: Int(min(summary.ok, 12))))
                        .foregroundStyle(palette.green)
                }
                if summary.warn > 0 {
                    Text(String(repeating: "○", count: Int(min(summary.warn, 12))))
                        .foregroundStyle(palette.amber)
                }
                if summary.bad > 0 {
                    Text(String(repeating: "✕", count: Int(min(summary.bad, 12))))
                        .foregroundStyle(palette.red)
                }
                if summary.other > 0 {
                    Text(String(repeating: "·", count: Int(min(summary.other, 12))))
                        .foregroundStyle(palette.mute)
                }
            }
            .anvilMono(11, weight: .bold)
            .accessibilityLabel("\(summary.ok) pass, \(summary.warn) pending, \(summary.bad) fail")
        }
    }
}

/// Inline checks rollup string (`N pass · M pending · K fail`).
public struct ChecksSummaryLine: View {
    @Environment(\.anvilPalette) private var palette
    public let summary: FfiCheckSummary

    public init(summary: FfiCheckSummary) {
        self.summary = summary
    }

    public var body: some View {
        HStack(spacing: 6) {
            if summary.total == 0 {
                Text("no checks").foregroundStyle(palette.mute)
            } else {
                if summary.ok > 0 {
                    Text("\(summary.ok) pass").foregroundStyle(palette.green)
                }
                if summary.warn > 0 {
                    Text("\(summary.warn) pending").foregroundStyle(palette.amber)
                }
                if summary.bad > 0 {
                    Text("\(summary.bad) fail").foregroundStyle(palette.red)
                }
                if summary.other > 0 {
                    Text("\(summary.other) other").foregroundStyle(palette.mute)
                }
            }
        }
        .anvilMono(12)
    }
}

/// Failing/pending checks listed by name first, then passing count — reused in Merge & Promote sheets.
public struct ChecksMetaBanner: View {
    @Environment(\.anvilPalette) private var palette
    public let runs: [FfiCheckRun]

    public init(runs: [FfiCheckRun]) {
        self.runs = runs
    }

    public var body: some View {
        let sorted = sortCheckRuns(runs: runs)
        let nonOk = sorted.filter { classifyCheck(state: $0.state) != .ok }
        let okCount = runs.count - nonOk.count
        VStack(alignment: .leading, spacing: 4) {
            if runs.isEmpty {
                Text("no checks")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.mute)
            } else {
                ForEach(nonOk, id: \.name) { run in
                    let isBad = classifyCheck(state: run.state) == .bad
                    Text("\(isBad ? "✕" : "○") \(run.name)")
                        .anvilMono(12, weight: .semibold)
                        .foregroundStyle(isBad ? palette.red : palette.amber)
                }
                if okCount > 0 {
                    Text("✓ \(AnvilFormatter.plural(okCount, "check")) pass")
                        .anvilMono(12)
                        .foregroundStyle(palette.green)
                }
            }
        }
    }
}

/// Label chips for issues and PRs.
public struct LabelPillsView: View {
    @Environment(\.anvilPalette) private var palette
    public let labels: [String]

    public init(_ labels: [String]) {
        self.labels = labels
    }

    public var body: some View {
        if !labels.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(labels, id: \.self) { label in
                        Text(label)
                            .anvilMono(10, weight: .medium)
                            .foregroundStyle(palette.mute)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(palette.line, in: Capsule())
                    }
                }
            }
        }
    }
}

/// Concise single-line muted empty state matching the Web UI design rule.
public struct AnvilEmptyState: View {
    @Environment(\.anvilPalette) private var palette
    public let message: String

    public init(_ message: String) {
        self.message = message
    }

    public var body: some View {
        Text(message)
            .anvilMono(13)
            .foregroundStyle(palette.mute)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 16)
    }
}

/// Verbatim error banner with optional retry button.
public struct AnvilErrorBanner: View {
    @Environment(\.anvilPalette) private var palette
    public let message: String
    public var retry: (() -> Void)?

    public init(_ message: String, retry: (() -> Void)? = nil) {
        self.message = message
        self.retry = retry
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(palette.red)
            Text(message)
                .anvilMono(12)
                .foregroundStyle(palette.red)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let retry {
                Button("Retry", action: retry)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(palette.link)
            }
        }
        .anvilCard(palette, highlighted: palette.red.opacity(0.6))
    }
}

public struct AnvilLoadingView: View {
    @Environment(\.anvilPalette) private var palette
    public let label: String

    public init(_ label: String = "loading…") {
        self.label = label
    }

    public var body: some View {
        HStack(spacing: 8) {
            ProgressView()
                .controlSize(.small)
            Text(label)
                .anvilMono(12)
                .foregroundStyle(palette.mute)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 12)
    }
}

/// Safe monospace markdown view (no HTML execution; fenced code blocks render in scrollable cards).
public struct MarkdownBlockView: View {
    @Environment(\.anvilPalette) private var palette
    public let text: String

    public init(_ text: String) {
        self.text = text
    }

    private enum Block: Identifiable {
        case prose(id: Int, content: String)
        case code(id: Int, language: String, content: String)

        var id: Int {
            switch self {
            case let .prose(id, _), let .code(id, _, _): id
            }
        }
    }

    private var blocks: [Block] {
        var result: [Block] = []
        let lines = text.replacingOccurrences(of: "\r\n", with: "\n").split(separator: "\n", omittingEmptySubsequences: false)
        var proseBuffer: [Substring] = []
        var codeBuffer: [Substring] = []
        var inCode = false
        var codeLang = ""
        var nextID = 0

        func flushProse() {
            let joined = proseBuffer.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if !joined.isEmpty {
                result.append(.prose(id: nextID, content: joined))
                nextID += 1
            }
            proseBuffer.removeAll(keepingCapacity: true)
        }

        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if inCode {
                    result.append(.code(id: nextID, language: codeLang, content: codeBuffer.joined(separator: "\n")))
                    nextID += 1
                    codeBuffer.removeAll(keepingCapacity: true)
                    inCode = false
                    codeLang = ""
                } else {
                    flushProse()
                    inCode = true
                    codeLang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                }
            } else if inCode {
                codeBuffer.append(line)
            } else {
                proseBuffer.append(line)
            }
        }

        if inCode {
            result.append(.code(id: nextID, language: codeLang, content: codeBuffer.joined(separator: "\n")))
        } else {
            flushProse()
        }
        return result
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(blocks) { block in
                switch block {
                case let .prose(_, content):
                    if let attributed = try? AttributedString(
                        markdown: content,
                        options: AttributedString.MarkdownParsingOptions(
                            interpretedSyntax: .inlineOnlyPreservingWhitespace
                        )
                    ) {
                        Text(attributed)
                            .font(.system(size: 13))
                            .foregroundStyle(palette.fg)
                            .tint(palette.link)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    } else {
                        Text(content)
                            .font(.system(size: 13))
                            .foregroundStyle(palette.fg)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                case let .code(_, language, content):
                    VStack(alignment: .leading, spacing: 4) {
                        if !language.isEmpty {
                            Text(language)
                                .anvilMono(10, weight: .semibold)
                                .foregroundStyle(palette.mute)
                        }
                        ScrollView(.horizontal, showsIndicators: false) {
                            Text(content)
                                .anvilMono(12)
                                .foregroundStyle(palette.fg)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(palette.bg, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .strokeBorder(palette.line, lineWidth: 1)
                    )
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Shared Write / Preview markdown composer used across Issues, PRs, and inline diff comments.
public struct MarkdownComposerView<Actions: View>: View {
    @Environment(\.anvilPalette) private var palette
    @Binding public var text: String
    public let placeholder: String
    public let isBusy: Bool
    public let errorMessage: String?
    public let minHeight: CGFloat
    @ViewBuilder public let actions: () -> Actions

    @State private var preview = false

    public init(
        text: Binding<String>,
        placeholder: String,
        isBusy: Bool = false,
        errorMessage: String? = nil,
        minHeight: CGFloat = 96,
        @ViewBuilder actions: @escaping () -> Actions
    ) {
        self._text = text
        self.placeholder = placeholder
        self.isBusy = isBusy
        self.errorMessage = errorMessage
        self.minHeight = minHeight
        self.actions = actions
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Picker("Mode", selection: $preview) {
                    Text("Write").tag(false)
                    Text("Preview").tag(true)
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 180)
                Spacer()
                if isBusy {
                    ProgressView().controlSize(.small)
                }
            }

            if preview {
                Group {
                    if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text("nothing to preview")
                            .font(.system(size: 12))
                            .foregroundStyle(palette.mute)
                    } else {
                        MarkdownBlockView(text)
                    }
                }
                .frame(maxWidth: .infinity, minHeight: minHeight, alignment: .topLeading)
                .padding(10)
                .background(palette.bg, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.line, lineWidth: 1)
                )
            } else {
                ZStack(alignment: .topLeading) {
                    TextEditor(text: $text)
                        .anvilMono(14)
                        .foregroundStyle(palette.fg)
                        .scrollContentBackground(.hidden)
                        .frame(minHeight: minHeight)
                        .padding(6)
                    if text.isEmpty {
                        Text(placeholder)
                            .anvilMono(13)
                            .foregroundStyle(palette.mute)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 14)
                            .allowsHitTesting(false)
                    }
                }
                .background(palette.bg, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.edge, lineWidth: 1)
                )
            }

            if let errorMessage {
                AnvilErrorBanner(errorMessage)
            }

            HStack(spacing: 10) {
                Spacer()
                actions()
            }
        }
        .anvilCard(palette)
    }
}

/// Shared ref/branch dropdown menu matching `refPicker()` in `dist/@/views/code.js`.
public struct BranchPickerMenu: View {
    @Environment(\.anvilPalette) private var palette
    public let currentRef: String
    public let branches: [String]
    public let onSelect: (String) -> Void

    public init(currentRef: String, branches: [String], onSelect: @escaping (String) -> Void) {
        self.currentRef = currentRef
        self.branches = branches
        self.onSelect = onSelect
    }

    private var options: [String] {
        let base = branches.isEmpty ? [currentRef] : branches
        return base.contains(currentRef) ? base : [currentRef] + base
    }

    public var body: some View {
        Menu {
            ForEach(options, id: \.self) { branch in
                Button {
                    onSelect(branch)
                } label: {
                    if branch == currentRef {
                        Label(branch, systemImage: "checkmark")
                    } else {
                        Text(branch)
                    }
                }
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "arrow.triangle.branch")
                    .font(.system(size: 11, weight: .semibold))
                Text(currentRef)
                    .anvilMono(12, weight: .semibold)
                    .lineLimit(1)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 10))
            }
            .foregroundStyle(palette.fg)
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .anvilGlassSurface(cornerRadius: 8, interactive: true)
        }
    }
}

/// Reusable monospace filter input bar.
public struct FilterFieldBar: View {
    @Environment(\.anvilPalette) private var palette
    @Binding public var text: String
    public let placeholder: String

    public init(text: Binding<String>, placeholder: String) {
        self._text = text
        self.placeholder = placeholder
    }

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 12))
                .foregroundStyle(palette.mute)
            TextField(placeholder, text: $text)
                .anvilMono(13)
                .foregroundStyle(palette.fg)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
            if !text.isEmpty {
                Button {
                    text = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(palette.mute)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(palette.card, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(palette.edge, lineWidth: 1)
        )
    }
}

/// Renders text with case-insensitive query hits highlighted.
public struct HighlightedText: View {
    @Environment(\.anvilPalette) private var palette
    public let text: String
    public let query: String
    public let fontSize: CGFloat

    public init(_ text: String, query: String, fontSize: CGFloat = 13) {
        self.text = text
        self.query = query
        self.fontSize = fontSize
    }

    public var body: some View {
        let segments = AnvilFormatter.highlightSegments(text: text, query: query)
        let built = segments.reduce(AttributedString()) { acc, item in
            var chunk = AttributedString(item.part)
            if item.isHit {
                chunk.backgroundColor = palette.amber.opacity(0.32)
                chunk.foregroundColor = palette.fg
            }
            return acc + chunk
        }
        Text(built)
            .anvilMono(fontSize)
            .foregroundStyle(palette.fg)
    }
}

/// Protected-branch typed confirmation field shared by MergeSheet and PromoteSheet.
public struct ProtectedConfirmField: View {
    @Environment(\.anvilPalette) private var palette
    public let baseBranch: String
    @Binding public var typed: String

    public init(baseBranch: String, typed: Binding<String>) {
        self.baseBranch = baseBranch
        self._typed = typed
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 4) {
                Image(systemName: "shield.lefthalf.filled")
                    .foregroundStyle(palette.amber)
                Text("Protected branch · type ")
                    .foregroundStyle(palette.mute)
                + Text(baseBranch)
                    .fontWeight(.bold)
                    .foregroundStyle(palette.fg)
                + Text(" to confirm")
                    .foregroundStyle(palette.mute)
            }
            .anvilMono(12)

            TextField("Type \(baseBranch)", text: $typed)
                .font(.system(size: 14))
                .foregroundStyle(palette.fg)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(palette.bg, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(typed == baseBranch ? palette.green : palette.amber, lineWidth: 1)
                )
        }
    }
}
