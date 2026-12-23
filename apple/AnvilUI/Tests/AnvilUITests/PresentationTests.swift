import AnvilFFI
import AnvilUI
import Testing

@Suite("Presentation contract across the Rust bridge")
struct PresentationTests {
    @Test("Only an open, non-draft PR displays as open")
    func drafts() {
        #expect(pullDisplayState(state: "open", draft: true) == "draft")
        #expect(pullDisplayState(state: "open", draft: false) == "open")
        #expect(pullDisplayState(state: "closed", draft: true) == "closed")
        #expect(pullDisplayState(state: "merged", draft: true) == "merged")
    }

    @Test("Checks require live execution and fresh evidence")
    func checks() {
        var check = FfiCheckRun(repo: "atlas", sha: "abcd", name: "build", state: "running",
                                summary: "", updatedAt: 100)
        #expect(checkIsActive(run: check, live: true, now: 145))
        #expect(!checkIsActive(run: check, live: true, now: 146))
        #expect(!checkIsActive(run: check, live: false, now: 110))
        #expect(!checkIsActive(run: check, live: true, now: 99))
        #expect(checkStatusNote(runs: nil) == "Checks unavailable")
        #expect(checkStatusTone(runs: []) == .other)
        #expect(checkStatusTone(runs: [check]) == .warn)
        for state in ["queued", "pending", "waiting", "unknown", "failed", "pass"] {
            check.state = state
            #expect(!checkIsActive(run: check, live: true, now: 111))
        }
        #expect(checkStatusTone(runs: [check]) == .ok)
        check.state = "failed"
        #expect(checkStatusTone(runs: [check]) == .bad)
        #expect(checkStatusNote(runs: [check]) == "1 check failed")
    }

    @Test("Work rows prioritize failures and keep a count for hidden labels")
    func workRows() {
        var run = FfiCheckRun(repo: "atlas", sha: "abcd", name: "build", state: "running",
                              summary: "", updatedAt: 100)
        let active = run
        run.state = "failed"
        #expect(checkCaption(runs: [active, run]) == "1 failed")
        #expect(checkCaption(runs: [active]) == "1 pending")
        #expect(checkCaption(runs: []) == "")
        let labels = labelCaption(labels: ["ui", "cache", "sync", "docs"])
        #expect(labels.names == "ui · cache")
        #expect(labels.more == "+2")
        #expect(labelCaption(labels: ["ui", "cache"]).more == nil)
    }

    @Test("Nested styles and safe links survive the Markdown bridge")
    func markdownRuns() {
        let blocks = markdownBlocks(text: "**Fix _nested_ `#23` [source](src/lib.rs#L4)**",
                                    context: FfiMdContext(repo: "atlas", gitRef: "topic", commitsEnabled: true, source: .discussion))
        guard case let .paragraph(runs) = blocks.first else {
            Issue.record("Missing formatted paragraph")
            return
        }
        #expect(runs.contains { $0.text == "nested" && $0.bold && $0.italic })
        #expect(runs.contains { $0.text == "#23" && $0.bold && $0.code && $0.target == nil })
        #expect(runs.contains { $0.text == "source" && $0.bold && $0.target != nil })
    }

    @Test("Code spans, nested emphasis and URL labels stay literal across the Markdown bridge")
    func markdownLiterals() {
        let runs = { (text: String) -> [FfiMdSpan] in
            let blocks = markdownBlocks(text: text, context: FfiMdContext(repo: "atlas", gitRef: "topic", commitsEnabled: true, source: .discussion))
            guard case let .paragraph(runs) = blocks.first else { return [] }
            return runs
        }
        let nested = runs("*outer **bold** end*")
        #expect(nested.map(\.text).joined() == "outer bold end")
        #expect(nested.contains { $0.text == "bold" && $0.bold && $0.italic })
        let code = runs("**use `a ** #23` now**")
        #expect(code.contains { $0.text == "a ** #23" && $0.code && $0.target == nil })
        #expect(code.allSatisfy { $0.target == nil })
        let url = runs("<https://example.com/a~~hidden~~b>")
        #expect(url.count == 1 && url.first?.text == "https://example.com/a~~hidden~~b" && url.first?.strike == false)
    }

    @Test("Wrapped lines flow in files and stay in discussions")
    func markdownLineBreaks() {
        let text = { (source: FfiMdSource) -> String in
            let blocks = markdownBlocks(text: "a code browser,\ncommits  \nand compares",
                                        context: FfiMdContext(source: source))
            guard case let .paragraph(runs) = blocks.first else { return "" }
            return runs.map(\.text).joined()
        }
        #expect(text(.file) == "a code browser, commits\nand compares")
        #expect(text(.discussion) == "a code browser,\ncommits\nand compares")
    }

    @Test("New PRs require a source and never silently drop malformed issue links")
    func create() {
        let form = { (head: String, issue: String) in
            validatePrForm(head: head, base: "staging", title: "Fix indexing", issue: issue)
        }
        #expect(form("", "7").error != nil)
        #expect(form("staging", "").error != nil)
        #expect(form("cache", "7_").error != nil)
        #expect(form("cache", "#7").issue == 7)
        #expect(form("cache", "").error == nil)
    }

    @Test("Syntax and emphasis preserve grapheme contents and scalar boundaries")
    func content() {
        let diff = "e\u{301}😀 + 42"
        let spans = syntaxRuns(path: "cache.rs", text: diff, emphasis: FfiEmphasisSpan(start: 2, end: 3))
        #expect(spans.map(\.text).joined() == diff)
        #expect(spans.filter(\.emphasized).map(\.text).joined() == "😀")
        #expect(spans.contains { $0.role == .number && $0.text == "42" })
        let article = markdownBlocks(text: "## Cache\n\n```rust\nlet x = 42;\n```", context: FfiMdContext(source: .discussion))
        #expect(article.count == 2)
        guard case .heading(2, _) = article.first, case .codeBlock("rust", _) = article.last else {
            Issue.record("Expected a heading followed by a Rust fence")
            return
        }
    }

    @Test("PR timeline ignores other PRs and old head checks, with deterministic ordering")
    func timeline() {
        func event(_ seq: Int64, _ kind: String, _ data: String) -> FfiForgeEvent {
            FfiForgeEvent(seq: seq, ts: 10, repo: "atlas", kind: kind, actor: "dev", dataJson: data)
        }
        let items = [
            event(4, "check.updated", #"{"name":"lint","sha":"abcd","state":"failed"}"#),
            event(2, "pr.opened", #"{"number":14}"#),
            event(1, "pr.opened", #"{"number":4}"#),
            event(3, "check.updated", #"{"name":"lint","sha":"old","state":"pass"}"#)
        ]
        let timeline = pullTimeline(events: items, number: 14, head: "abcd")
        #expect(timeline.map(\.seq) == [2,4])
        #expect(timeline.last?.checkClass == .bad)
    }

    @Test("A branch placeholder is never a selectable value")
    func branchPlaceholder() {
        #expect(BranchPickerMenu.options(currentRef: "", branches: []) == [])
        #expect(BranchPickerMenu.options(currentRef: "", branches: ["main"]) == ["main"])
        #expect(BranchPickerMenu.options(currentRef: "feat", branches: ["main"]) == ["feat", "main"])
        #expect(BranchPickerMenu.options(currentRef: "main", branches: ["main"]) == ["main"])
    }

    @Test("PR edits use shared validation and send only changed fields")
    func prEdits() {
        let unchanged = validatePrEdit(openedTitle: "Fix", openedBody: "b", title: " Fix ", body: "b")
        #expect(unchanged.title == nil && unchanged.body == nil && unchanged.error == nil)
        let renamed = validatePrEdit(openedTitle: "Fix", openedBody: "b", title: " Fix cache ", body: "b")
        #expect(renamed.title == "Fix cache" && renamed.body == nil)
        #expect(validatePrEdit(openedTitle: "Fix", openedBody: "", title: "  ", body: "").error == "Enter a PR title")
    }

    @Test("A remote title change during a body-only edit never sends the stale title")
    func prEditPinsOpenedValues() {
        var draft = PrEditDraft(title: "Fix", body: "b")
        draft.body = "b2"
        // A live refresh retitles the PR remotely to "Fix cache"; comparing the untouched "Fix"
        // against it would send "Fix" back. The draft keeps its own baseline, so only the body goes.
        let remoteTitle = "Fix cache"
        #expect(draft.openedTitle != remoteTitle)
        #expect(validatePrEdit(openedTitle: remoteTitle, openedBody: "b", title: draft.title, body: draft.body).title == "Fix")
        #expect(draft.edit.title == nil)
        #expect(draft.edit.body == "b2")
    }

    @Test("An older PR load finishing after a newer head loads never publishes its checks")
    func outOfOrderLoads() {
        var gate = PullLoadGate()
        let older = gate.begin()
        let newer = gate.begin()
        // The newer load finishes first and shows head "new".
        #expect(gate.accepts(newer, fetchedHead: "new", currentHead: "new"))
        // The older load (head "old") completes afterwards and is rejected.
        #expect(!gate.accepts(older))
        #expect(!gate.accepts(older, fetchedHead: "old", currentHead: "new"))
        // Even the newest load is rejected if the shown head no longer matches what it fetched.
        #expect(!gate.accepts(newer, fetchedHead: "old", currentHead: "new"))
    }

    @Test("Diff loads publish only for the newest request and the head still shown")
    func outOfOrderDiffLoads() {
        var gate = PullLoadGate()
        let older = gate.beginDiff()
        let newer = gate.beginDiff()
        #expect(gate.acceptsDiff(newer, fetchedHead: "a", currentHead: "a"))
        // A delayed older response never overwrites the newer diff.
        #expect(!gate.acceptsDiff(older, fetchedHead: "a", currentHead: "a"))
        // An edit or refresh moves the head while the newest diff load is in flight: it is dropped.
        gate.dropDiff()
        #expect(!gate.acceptsDiff(newer))
        #expect(!gate.acceptsDiff(newer, fetchedHead: "a", currentHead: "b"))
        let forNewHead = gate.beginDiff()
        #expect(gate.acceptsDiff(forNewHead, fetchedHead: "b", currentHead: "b"))
        // Diff ordering is independent of the PR load generation.
        _ = gate.begin()
        #expect(gate.acceptsDiff(forNewHead))
    }

    @Test("Typing during a slow save is kept as a pending edit instead of being discarded")
    func delayedSaveKeepsNewerInput() {
        var draft = PrEditDraft(title: "Fix", body: "b")
        draft.title = "Fix cache"
        let submitted = draft
        #expect(submitted.edit.title == "Fix cache")
        // The user keeps typing while the request is in flight.
        draft.body = "b2"
        let closes = draft.didSave(submitted, title: "Fix cache", body: "b")
        #expect(!closes)
        #expect(draft.title == "Fix cache" && draft.body == "b2")
        // Only the newer body remains to send; the saved title is the new baseline.
        #expect(draft.edit.title == nil && draft.edit.body == "b2")

        var idle = PrEditDraft(title: "Fix", body: "b")
        idle.title = " Fix cache "
        let sent = idle
        let idleCloses = idle.didSave(sent, title: "Fix cache", body: "b")
        #expect(idleCloses)
    }

    @Test("A remote body edit during a title-only save is adopted, never sent back stale")
    func delayedSaveAdoptsConcurrentRemoteEdit() {
        var draft = PrEditDraft(title: "Fix", body: "b")
        draft.title = "Fix cache"
        let submitted = draft
        #expect(submitted.edit.title == "Fix cache" && submitted.edit.body == nil)
        // The operator keeps typing the title while the request is in flight...
        draft.title = "Fix cache race"
        // ...and another user rewrote the body, which the server response carries.
        let closes = draft.didSave(submitted, title: "Fix cache", body: "remote body")
        #expect(!closes)
        // The untouched body follows the server; the newer title stays pending.
        #expect(draft.title == "Fix cache race" && draft.body == "remote body")
        // The next save sends only the title and leaves the remote body alone.
        #expect(draft.edit.title == "Fix cache race" && draft.edit.body == nil)
        let next = draft
        let settles = draft.didSave(next, title: "Fix cache race", body: "remote body")
        #expect(settles)
        #expect(draft.body == "remote body")
    }
}
