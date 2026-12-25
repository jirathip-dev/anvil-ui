import AnvilFFI
import SwiftUI

/// What is known about the checks of one commit. Checks that are still loading are not a failure.
public enum HeadChecks: Equatable, Sendable {
    case loading
    case unavailable
    case ready([FfiCheckRun])

    init(runs: [FfiCheckRun]?, loading: Bool) {
        self = runs.map(Self.ready) ?? (loading ? .loading : .unavailable)
    }

    var runs: [FfiCheckRun]? {
        if case let .ready(runs) = self { runs } else { nil }
    }

    var note: String { self == .loading ? "Loading checks…" : checkStatusNote(runs: runs) }
    var tone: FfiTone { self == .loading ? .quiet : checksTone(runs: runs) }
}

/// What the checks of a pull request say.
struct CheckSummary: View {
    @Environment(\.anvilPalette) private var palette
    let checks: HeadChecks
    var live = false

    var body: some View {
        HStack(spacing: Metrics.inline) {
            CheckActivity(runs: checks.runs ?? [], live: live)
            Text(checks.note).font(.subheadline.weight(.medium)).foregroundStyle(palette.color(checks.tone))
        }
    }
}

/// The checks of the commit a sheet is about to merge. It loads them itself and follows live updates, so a
/// sheet that opens before they are known corrects itself.
struct ConfirmChecks: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String
    let sha: String
    @State private var checks: HeadChecks

    init(store: AnvilAppStore, repo: String, sha: String, known: HeadChecks = .loading) {
        self.store = store
        self.repo = repo
        self.sha = sha
        _checks = State(initialValue: known)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            CheckSummary(checks: checks)
            ForEach(sortCheckRuns(runs: checks.runs ?? []).filter { classifyCheck(state: $0.state) != .ok }, id: \.name) { run in
                HStack {
                    Text(run.name).anvilMono(12)
                    Spacer()
                    Text(run.state).font(.caption).foregroundStyle(palette.color(stateTone(state: run.state)))
                }
            }
        }
        .liveLoad(store, id: sha, load: load)
    }

    private func load() async {
        let runs = sha.isEmpty ? nil : try? await store.listChecks(repo: repo, sha: sha)
        guard !Task.isCancelled else { return }
        checks = HeadChecks(runs: runs, loading: false)
    }
}
