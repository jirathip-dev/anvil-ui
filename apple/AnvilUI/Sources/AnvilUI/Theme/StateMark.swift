import AnvilFFI
import SwiftUI

/// One state as a colored icon with a spoken label and a tooltip.
struct StateIcon: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.accessibilityReduceMotion) private var reduce
    let mark: FfiMark
    var running = false

    var body: some View {
        Image(systemName: mark.symbol)
            .foregroundStyle(palette.color(mark.tone))
            .symbolEffect(.pulse, options: .repeating, isActive: running && !reduce)
            .accessibilityLabel(mark.label)
            .help(mark.label)
    }
}

/// The words of a rare or failed state.
struct StateWords: View {
    @Environment(\.anvilPalette) private var palette
    let mark: FfiMark?

    var body: some View {
        if let mark, let words = mark.words {
            Text(words).fontWeight(.medium).foregroundStyle(palette.color(mark.tone)).fixedSize()
        }
    }
}

/// A state written as a word, for detail pages.
struct StatePill: View {
    @Environment(\.anvilPalette) private var palette
    let text: String
    let tone: FfiTone

    init(_ text: String, tone: FfiTone = .quiet) {
        self.text = text
        self.tone = tone
    }

    static func forState(_ state: String) -> StatePill {
        StatePill(state, tone: stateTone(state: state))
    }

    /// A closed issue is done, unlike a closed pull request.
    static func forIssue(_ state: String) -> StatePill {
        StatePill(state, tone: issueMark(state: state).tone)
    }

    var body: some View {
        Text(text.prefix(1).uppercased() + text.dropFirst())
            .font(.caption.weight(.semibold))
            .foregroundStyle(palette.color(tone))
            .fixedSize(horizontal: true, vertical: false)
    }
}

/// A pull request or issue in a list: its state on the left, its checks and age on the right.
struct WorkRow<Facts: View>: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dynamicTypeSize) private var type
    let mark: FfiMark
    let name: String
    let title: String
    let age: String
    var checks: [FfiCheckRun] = []
    /// Replaces the mark of `checks` when only their result is known.
    var checksMark: FfiMark?
    var live = false
    @ViewBuilder let facts: () -> Facts

    var body: some View {
        let result = checksMark ?? AnvilFFI.checksMark(runs: checks)
        HStack(spacing: Metrics.inline) {
            StateIcon(mark: mark).font(.body).frame(minWidth: Metrics.slot, alignment: .leading)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: Metrics.inline) {
                    Text(name).bold().lineLimit(1).truncationMode(.middle).layoutPriority(1)
                    Text(title).lineLimit(type.isAccessibilitySize ? nil : 1)
                }
                .foregroundStyle(palette.fg)
                let layout = type.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
                    : AnyLayout(HStackLayout(spacing: Metrics.inline))
                layout {
                    StateWords(mark: mark)
                    StateWords(mark: result)
                    facts()
                }
                .font(.caption).foregroundStyle(palette.mute).lineLimit(type.isAccessibilitySize ? nil : 1)
            }
            Spacer(minLength: 0)
            VStack(alignment: .trailing, spacing: 4) {
                if let result {
                    WhileRunning(runs: checks, live: live) { StateIcon(mark: result, running: $0).font(.body) }
                }
                Text(age).font(.caption).monospacedDigit().foregroundStyle(palette.mute).fixedSize()
            }
        }
        .multilineTextAlignment(.leading)
        .padding(.vertical, Metrics.row)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Tells its content whether one of `runs` is running now. A stale or sleeping run is not.
struct WhileRunning<Content: View>: View {
    @Environment(\.scenePhase) private var phase
    let runs: [FfiCheckRun]
    let live: Bool
    @ViewBuilder let content: (Bool) -> Content

    var body: some View {
        if live && phase == .active && active(at: .now) {
            TimelineView(.periodic(from: .now, by: 1)) { tick in content(active(at: tick.date)) }
        } else {
            content(false)
        }
    }

    private func active(at date: Date) -> Bool {
        runs.contains { checkIsActive(run: $0, live: live, now: Int64(date.timeIntervalSince1970)) }
    }
}

/// Moving bars beside checks that are running now.
struct CheckActivity: View {
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.anvilPalette) private var palette
    let runs: [FfiCheckRun]
    let live: Bool

    var body: some View {
        WhileRunning(runs: runs, live: live) { running in
            if running {
                TimelineView(.animation(minimumInterval: 1 / 20, paused: reduce)) { clock in
                    let t = clock.date.timeIntervalSinceReferenceDate * 1000 / Metrics.cycleMilliseconds
                    HStack(spacing: 2) {
                        ForEach(0..<3, id: \.self) { i in
                            let wave = sin((t - Double(i) / 3) * 2 * Double.pi)
                            Capsule().frame(width: 2.5, height: reduce ? (i == 1 ? 13 : 7) : 9 + 4 * wave)
                        }
                    }
                    .foregroundStyle(palette.checking)
                    .frame(width: 14, height: 14)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Checks running")
                }
            }
        }
    }
}

extension FfiActivityRow {
    /// The page that shows the actor and the commit code of this event.
    func route(repo: String) -> RepoRoute? {
        if let issue { return .issue(repo: repo, number: issue) }
        if let pull { return .pullRequest(repo: repo, number: pull) }
        return commit.map { .commit(repo: repo, sha: $0) }
    }
}

extension AnvilPalette {
    func runColor(_ checkClass: FfiCheckClass?) -> Color {
        switch checkClass {
        case .ok: green
        case .warn: checking
        case .bad: red
        case .other, nil: fg
        }
    }
}
