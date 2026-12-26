import AnvilFFI
import SwiftUI
import Testing
@testable import AnvilUI

#if canImport(AppKit)
import AppKit
#endif

@Suite("Look")
struct LookTests {
    private static let eventKinds = [
        "pr.opened", "pr.merged", "pr.closed", "pr.reopened", "pr.commented", "pr.synchronize", "pr.edited",
        "issue.opened", "issue.updated", "issue.commented", "check.updated", "push", "branch.deleted", "something.new",
    ]

    private func event(_ kind: String, _ data: String) -> FfiForgeEvent {
        FfiForgeEvent(seq: 1, ts: 0, repo: "demo", kind: kind, actor: "ada", dataJson: data)
    }

    private func run(_ state: String) -> FfiCheckRun {
        FfiCheckRun(repo: "demo", sha: "abcd", name: "build", state: state, summary: "", updatedAt: 0)
    }

    private var marks: [FfiMark] {
        ["open", "draft", "merged", "closed", "odd"].map(pullMark)
            + ["open", "closed", "odd"].map(issueMark)
            + ["success", "pending", "failure", "cancelled", "odd"].compactMap { state in checksMark(runs: [run(state)]) }
            + Self.eventKinds.map {
                activityRow(event: event($0, #"{"number":7,"title":"Fix","state":"success","name":"build"}"#), canBrowse: true).mark
            }
    }

    @Test("Every state and event has a label")
    func labels() {
        for mark in marks { #expect(!mark.label.isEmpty, "\(mark.symbol)") }
        #expect(checksMark(runs: []) == nil)
        #expect(pullMark(state: "odd").words == "odd")
        #expect(pullMark(state: "open").words == nil)
        #expect(checksMark(runs: [run("failure")])?.words == "1 failed")
    }

    #if canImport(AppKit)
    @Test("Every state icon exists as a system symbol")
    func symbols() {
        for mark in marks {
            #expect(NSImage(systemSymbolName: mark.symbol, accessibilityDescription: nil) != nil, "\(mark.symbol)")
        }
    }
    #endif

    @Test("Activity rows open the page with the actor and the commit")
    func activityTargets() {
        let issue = activityRow(event: event("issue.opened", #"{"number":7,"title":"Fix diff"}"#), canBrowse: true)
        #expect(issue.route(repo: "demo") == .issue(repo: "demo", number: 7))
        #expect(issue.text.contains("#7") && issue.text.contains("Fix diff"))
        #expect(issue.actor == nil)

        let check = event("check.updated", #"{"name":"build","state":"success","sha":"fedcba9876"}"#)
        let linked = activityRow(event: check, canBrowse: true)
        #expect(linked.route(repo: "demo") == .commit(repo: "demo", sha: "fedcba9876"))
        #expect(linked.actor == "ada")
        let closed = activityRow(event: event("pr.closed", #"{"number":7,"head":"fix","base":"staging"}"#), canBrowse: true)
        #expect(closed.route(repo: "demo") == .pullRequest(repo: "demo", number: 7))
        #expect(closed.text == "#7 fix → staging")
        #expect(closed.actor == "ada")
        let plain = activityRow(event: check, canBrowse: false)
        #expect(plain.route(repo: "demo") == nil)
        #expect(plain.actor == "ada")
        #expect(!plain.text.contains("fedcba"))
    }

    @Test("An issue shows its state in one color")
    @MainActor func issueState() {
        for (state, tone) in [("open", FfiTone.quiet), ("closed", .passed), ("odd", .quiet)] {
            #expect(StatePill.forIssue(state).tone == tone)
            #expect(issueMark(state: state).tone == tone)
        }
    }

    @Test("Checks that are still loading are not a failure")
    func loadingChecks() {
        let known = { (runs: [FfiCheckRun]?, loading: Bool) in HeadChecks(runs: runs, loading: loading) }
        #expect(known(nil, true).tone == .quiet)
        #expect(known(nil, true).note == "Loading checks…")
        #expect(known(nil, false).tone == .failed)
        #expect(known(nil, false).note == "Checks unavailable")
        #expect(known([run("success")], true).tone == .passed)
    }

    @Test("Cards rise and fields sink in both appearances")
    @MainActor func depth() {
        for dark in [true, false] {
            let raised = SoftSurface.layers(.raised, dark: dark)
            #expect(raised.contains { !$0.inset && $0.opacity > 0 })
            let sunk = SoftSurface.layers(.sunk, dark: dark)
            #expect(sunk.allSatisfy { $0.inset })
        }
        #expect(SoftSurface.cardRadius > SoftSurface.controlRadius)
    }

    @Test("Only the needs-you tone is amber")
    func amber() {
        for palette in [AnvilPalette.cleanDark, .cleanLight] {
            for tone in [FfiTone.quiet, .open, .checking, .passed, .failed] {
                #expect(palette.color(tone) != palette.needsYou)
            }
            #expect(palette.color(.needsYou) == palette.needsYou)
        }
    }
}
