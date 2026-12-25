import AnvilFFI
import SwiftUI

extension FfiPullRequest {
    var displayState: String { pullDisplayState(state: state, draft: draft) }
}

/// System buttons otherwise place white labels on pastel fills in the dark scheme.
private struct ProminentAction: ViewModifier {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.isEnabled) private var enabled
    func body(content: Content) -> some View {
        content
            .foregroundStyle(enabled ? palette.bg : palette.mute)
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.roundedRectangle(radius: SoftSurface.controlRadius))
            .tint(palette.accent)
    }
}

extension View {
    func anvilPrimary() -> some View {
        modifier(ProminentAction())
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
        case .reconnecting, .off: palette.mute
        case .offline: palette.red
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

enum Metrics {
    static let inline: CGFloat = 8
    static let row: CGFloat = 12
    static let sheet: CGFloat = 16
    static let slot: CGFloat = 26
    static let cycleMilliseconds = 900.0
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
            .sharpEdges()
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
                .overlay(
                    RoundedRectangle(cornerRadius: SoftSurface.controlRadius, style: .continuous)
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
                .sunk()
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
            .raised()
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
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .sunk()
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
                chunk.backgroundColor = palette.hit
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
                    .foregroundStyle(palette.needsYou)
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
                .sunk()
                .overlay(
                    RoundedRectangle(cornerRadius: SoftSurface.controlRadius, style: .continuous)
                        .strokeBorder(typed == baseBranch ? palette.green : palette.needsYou, lineWidth: 1)
                )
        }
    }
}
