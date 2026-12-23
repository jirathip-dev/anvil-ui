import AnvilFFI
import SwiftUI

extension FfiPullRequest {
    var displayState: String { pullDisplayState(state: state, draft: draft) }
}

/// System buttons otherwise place white labels on pastel fills in the dark scheme.
private struct ProminentAction: ViewModifier {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.isEnabled) private var enabled
    let fill: Color?

    func body(content: Content) -> some View {
        content
            .foregroundStyle(enabled ? palette.bg : palette.mute)
            .buttonStyle(.borderedProminent)
            .tint(fill ?? palette.link)
    }
}

extension View {
    func anvilPrimary(_ fill: Color? = nil) -> some View {
        modifier(ProminentAction(fill: fill))
    }
}

/// Header live connection indicator.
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
        .fixedSize(horizontal: true, vertical: false)
        .padding(.horizontal, 5)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Connection \(label)")
    }
}

/// A quiet, text-only state marker.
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
        case .closed: palette.red
        case .neutral: palette.mute
        }
    }

    public var body: some View {
        Text(text.prefix(1).uppercased() + text.dropFirst())
            .font(.caption.weight(.semibold))
            .foregroundStyle(tint)
            .fixedSize(horizontal: true, vertical: false)
    }
}

struct WorkRow<Facts: View>: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dynamicTypeSize) private var type
    let symbol: String
    let number: UInt64
    let title: String
    let state: String
    let age: String
    @ViewBuilder let facts: () -> Facts

    private var tint: Color {
        switch state {
        case "open": palette.green
        case "closed": palette.red
        case "merged": palette.purple
        default: palette.mute
        }
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
            Image(systemName: symbol).foregroundStyle(tint).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
                    Text("#\(number)").bold().fixedSize()
                    Text(title).lineLimit(type.isAccessibilitySize ? nil : 1)
                    Spacer(minLength: 0)
                    Text(age).font(.caption).monospacedDigit().foregroundStyle(palette.mute).fixedSize()
                }
                .foregroundStyle(palette.fg)
                let layout = type.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
                    : AnyLayout(HStackLayout(spacing: Metrics.inline))
                layout {
                    StatePill.forState(state)
                    facts()
                }
                .font(.caption).foregroundStyle(palette.mute).lineLimit(type.isAccessibilitySize ? nil : 1)
            }
        }
        .multilineTextAlignment(.leading)
        .padding(.vertical, Metrics.row)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

enum Metrics {
    static let inline: CGFloat = 8
    static let row: CGFloat = 12
    static let sheet: CGFloat = 16
    static let cycleMilliseconds = 900.0
}

/// Restrict the animation timeline to a live, actively executing check. Sleeping,
/// cached and expired checks continue to show their textual state.
struct CheckActivity: View {
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.scenePhase) private var phase
    @Environment(\.anvilPalette) private var palette
    let runs: [FfiCheckRun]
    let live: Bool

    var body: some View {
        if live && phase == .active && active(at: .now) {
            TimelineView(.periodic(from: .now, by: 1)) { tick in
                if active(at: tick.date) {
                    TimelineView(.animation(minimumInterval: 1 / 20, paused: reduce)) { clock in
                        let t = clock.date.timeIntervalSinceReferenceDate * 1000 / Metrics.cycleMilliseconds
                        HStack(spacing: 2) {
                            ForEach(0..<3, id: \.self) { i in
                                let wave = sin((t - Double(i) / 3) * 2 * Double.pi)
                                Capsule().frame(width: 2.5, height: reduce ? (i == 1 ? 13 : 7) : 9 + 4 * wave)
                            }
                        }
                        .foregroundStyle(palette.link)
                        .frame(width: 14, height: 14)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel("Checks running")
                    }
                }
            }
        }
    }

    private func active(at date: Date) -> Bool {
        runs.contains { checkIsActive(run: $0, live: live, now: Int64(date.timeIntervalSince1970)) }
    }
}

struct InlineFact: View {
    let symbol: String
    let text: String

    init(_ symbol: String, _ text: String) {
        self.symbol = symbol
        self.text = text
    }

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: symbol).imageScale(.small).accessibilityHidden(true)
            Text(text)
        }
        .font(.caption)
        .accessibilityElement(children: .combine)
    }
}

/// Compact check status dots.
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
                    Text("\(summary.ok) passed").foregroundStyle(palette.green)
                }
                if summary.warn > 0 {
                    Text("\(summary.warn) pending").foregroundStyle(palette.amber)
                }
                if summary.bad > 0 {
                    Text("\(summary.bad) failed").foregroundStyle(palette.red)
                }
                if summary.other > 0 {
                    Text("\(summary.other) other").foregroundStyle(palette.mute)
                }
            }
        }
        .anvilMono(12)
    }
}

extension AnvilPalette {
    func checkTone(_ runs: [FfiCheckRun]?) -> Color {
        switch checkStatusTone(runs: runs) {
        case .ok: green
        case .bad: red
        case .warn: amber
        case .other: mute
        }
    }

    func mergeTint(_ runs: [FfiCheckRun]?) -> Color {
        checkStatusTone(runs: runs) == .ok ? green : link
    }
}

/// Preserve unavailable and unclassified results when confirming a write.
public struct ChecksMetaBanner: View {
    @Environment(\.anvilPalette) private var palette
    public let runs: [FfiCheckRun]?

    public init(runs: [FfiCheckRun]?) { self.runs = runs }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(checkStatusNote(runs: runs))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(palette.checkTone(runs))
            ForEach(sortCheckRuns(runs: runs ?? []).filter { classifyCheck(state: $0.state) != .ok }, id: \.name) { run in
                HStack {
                    Text(run.name).anvilMono(12)
                    Spacer()
                    Text(run.state).font(.caption).foregroundStyle(palette.checkTone([run]))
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

/// Shared Write / Preview markdown composer used across Issues, PRs, and inline diff comments.
public struct MarkdownComposerView<Actions: View>: View {
    @Environment(\.anvilPalette) private var palette
    @Binding public var text: String
    public let scope: MarkdownScope
    public let placeholder: String
    public let isBusy: Bool
    public let errorMessage: String?
    public let minHeight: CGFloat
    @ViewBuilder public let actions: () -> Actions

    @State private var preview = false

    public init(
        text: Binding<String>,
        scope: MarkdownScope,
        placeholder: String,
        isBusy: Bool = false,
        errorMessage: String? = nil,
        minHeight: CGFloat = 96,
        @ViewBuilder actions: @escaping () -> Actions
    ) {
        self._text = text
        self.scope = scope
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
                        MarkdownBlockView(text, scope: scope)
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
    /// Shown while `currentRef` is empty. Never offered as a selectable branch.
    public let placeholder: String
    public let onSelect: (String) -> Void

    public init(
        currentRef: String,
        branches: [String],
        placeholder: String = "Choose branch",
        onSelect: @escaping (String) -> Void
    ) {
        self.currentRef = currentRef
        self.branches = branches
        self.placeholder = placeholder
        self.onSelect = onSelect
    }

    /// Selectable branch values: the known branches plus a current ref the list lacks.
    nonisolated public static func options(currentRef: String, branches: [String]) -> [String] {
        guard !currentRef.isEmpty, !branches.contains(currentRef) else { return branches }
        return [currentRef] + branches
    }

    private var options: [String] { Self.options(currentRef: currentRef, branches: branches) }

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
                Text(currentRef.isEmpty ? placeholder : currentRef)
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
