import AnvilFFI
import Observation

/// Which rows of a list may offer Merge. The core decides, and its answer counts only for the pull request and
/// the checks it was given. Answers arrive on their own, so a slow one never holds the list back.
@MainActor
@Observable
final class MergeOffers {
    private var allowed: [FfiShownPull] = []
    @ObservationIgnored private var shown: [FfiShownPull] = []
    @ObservationIgnored private let changes = RefreshSignals()

    func allows(_ pr: FfiPullRequest, runs: [FfiCheckRun]?) -> Bool {
        runs.map { allowed.contains(FfiShownPull(pr: pr, runs: $0)) } ?? false
    }

    /// Asks again for the rows on screen. Rows that are gone or changed lose their offer at once.
    func update(_ rows: [FfiShownPull]) {
        shown = rows
        allowed.removeAll { !rows.contains($0) }
        changes.send()
    }

    /// Answers every update until cancelled. Updates that arrive while one is answered become one.
    func follow(_ store: AnvilAppStore, repo: String) async {
        let updates = changes.subscribe()
        await answer(store, repo: repo)
        for await _ in updates {
            await answer(store, repo: repo)
        }
    }

    private func answer(_ store: AnvilAppStore, repo: String) async {
        let asked = shown
        let numbers = await (try? store.requireClient())?.mergeOffers(repo: repo, pulls: asked) ?? []
        guard !Task.isCancelled else { return }
        allowed = asked.filter { numbers.contains($0.pr.number) && shown.contains($0) }
    }
}
