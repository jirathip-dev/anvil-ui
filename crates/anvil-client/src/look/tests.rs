use serde_json::json;

use super::*;
use crate::theme::SchemeChoice;

fn run(state: &str) -> CheckRun {
    CheckRun {
        repo: "atlas".into(),
        name: "build".into(),
        sha: "f1".into(),
        state: state.into(),
        summary: String::new(),
        updated_at: 100,
    }
}

fn event(kind: &str, data: serde_json::Value) -> ForgeEvent {
    ForgeEvent {
        seq: 1,
        ts: 100,
        repo: "atlas".into(),
        kind: kind.into(),
        actor: "ada".into(),
        data,
    }
}

const EVENT_KINDS: [&str; 15] = [
    "pr.opened",
    "pr.merged",
    "pr.closed",
    "pr.reopened",
    "pr.synchronize",
    "pr.commented",
    "pr.edited",
    "issue.opened",
    "issue.updated",
    "issue.commented",
    "check.updated",
    "repo.created",
    "repo.mirrored",
    "repo.protection",
    "repo.owner_token_rotated",
];

#[test]
fn every_state_and_event_has_an_icon_and_a_label() {
    let pulls = ["open", "draft", "merged", "closed"].map(pull_mark);
    let issues = ["open", "closed"].map(issue_mark);
    let checks = ["pass", "running", "queued", "fail"].map(|state| checks_mark(&[run(state)]));
    let events =
        EVENT_KINDS.map(|kind| event_row(&event(kind, json!({"state": "pass"})), true).mark);
    let known = pulls
        .into_iter()
        .chain(issues)
        .chain(checks.into_iter().flatten())
        .chain(events);
    let mut seen = 0;
    for mark in known {
        assert_ne!(mark.icon, Icon::Dot, "{mark:?}");
        assert!(!mark.label.trim().is_empty(), "{mark:?}");
        assert_ne!(mark.tone, Tone::NeedsYou, "{mark:?}");
        seen += 1;
    }
    assert_eq!(seen, 4 + 2 + 4 + EVENT_KINDS.len());
}

#[test]
fn unknown_states_and_events_fall_back_to_their_text() {
    for mark in [
        pull_mark("parked"),
        issue_mark("parked"),
        event_row(&event("parked", json!({})), true).mark,
    ] {
        assert_eq!(mark.label, "parked");
        assert_eq!(mark.words.as_deref(), Some("parked"));
        assert_eq!((mark.icon, mark.tone), (Icon::Dot, Tone::Quiet));
    }
    assert_eq!(pull_mark(" ").words.as_deref(), Some("Unknown"));
    let skipped = checks_mark(&[run("pass"), run("skipped")]);
    assert_eq!(skipped.and_then(|m| m.words).as_deref(), Some("skipped"));
    let mixed = checks_mark(&[run("skipped"), run("neutral")]);
    assert_eq!(mixed.and_then(|m| m.words).as_deref(), Some("2 unknown"));
    assert_eq!(checks_mark(&[]), None);
    let odd = event_row(
        &event(
            "check.updated",
            json!({"name": "lint", "state": "skipped", "sha": "f1"}),
        ),
        true,
    );
    assert_eq!(
        (odd.mark.label.as_str(), odd.text.as_str()),
        ("Check skipped", "lint skipped")
    );
}

#[test]
fn only_failures_and_rare_states_keep_words() {
    for state in ["open", "draft", "merged"] {
        assert_eq!(pull_mark(state).words, None);
    }
    assert_eq!(pull_mark("closed").words.as_deref(), Some("Closed"));
    for state in ["pass", "running", "queued"] {
        assert_eq!(checks_mark(&[run(state)]).and_then(|m| m.words), None);
    }
    let failed = checks_mark(&[run("pass"), run("fail"), run("running")]);
    assert_eq!(failed.as_ref().map(|m| m.tone), Some(Tone::Failed));
    assert_eq!(failed.and_then(|m| m.words).as_deref(), Some("1 failed"));
    let tones = [("pass", Tone::Passed), ("running", Tone::Checking)];
    for (state, tone) in tones {
        assert_eq!(checks_mark(&[run(state)]).map(|m| m.tone), Some(tone));
    }
}

#[test]
fn activity_text_drops_the_actor_and_commit_when_a_page_shows_them() {
    let row = |kind: &str, data| event_row(&event(kind, data), true);
    let data =
        |state: &str| json!({"name": "unit tests", "state": state, "sha": "abcdef0123456789"});
    let check = |state: &str| row("check.updated", data(state));
    assert_eq!(check("running").text, "unit tests");
    assert_eq!(check("pass").text, "unit tests");
    assert_eq!(check("fail").text, "unit tests fail");
    assert_eq!(
        check("fail").target,
        Some(Route::Commit {
            repo: "atlas".into(),
            sha: "abcdef0123456789".into(),
        })
    );
    let unlinked = event_row(&event("check.updated", data("pass")), false);
    assert_eq!(
        (unlinked.target, unlinked.actor.as_deref()),
        (None, Some("ada"))
    );
    let pushed = row(
        "pr.synchronize",
        json!({"number": 7, "sha": "abcdef0123456789"}),
    );
    assert_eq!((pushed.text.as_str(), pushed.actor), ("#7", None));
    let mirrored = row(
        "repo.mirrored",
        json!({"branch": "staging", "remote": "origin"}),
    );
    assert_eq!(mirrored.text, "staging → origin");
    assert_eq!(mirrored.actor.as_deref(), Some("ada"));
}

#[test]
fn activity_keeps_the_actor_when_the_page_does_not_name_them() {
    let data = json!({"number": 7, "state": "closed", "name": "build", "sha": "f1"});
    for (kind, actor) in [
        ("pr.opened", None),
        ("pr.synchronize", None),
        ("pr.merged", None),
        ("pr.commented", None),
        ("issue.opened", None),
        ("issue.commented", None),
        ("pr.closed", Some("ada")),
        ("pr.reopened", Some("ada")),
        ("pr.edited", Some("ada")),
        ("issue.updated", Some("ada")),
        ("check.updated", Some("ada")),
    ] {
        let row = event_row(&event(kind, data.clone()), true);
        assert!(row.target.is_some(), "{kind}");
        assert_eq!(row.actor.as_deref(), actor, "{kind}");
    }
}

#[test]
fn closed_and_reopened_pulls_say_which_one_and_open_it() {
    let data = json!({"number": 7, "head": "fix/cache", "base": "staging"});
    for (kind, words) in [("pr.closed", "Closed"), ("pr.reopened", "Reopened")] {
        let row = event_row(&event(kind, data.clone()), true);
        assert_eq!(row.mark.words.as_deref(), Some(words));
        assert_eq!(row.text, "#7 fix/cache → staging");
        let Some(Route::PrDetail { repo, number, .. }) = row.target else {
            panic!("{kind} must open its pull request");
        };
        assert_eq!((repo.as_str(), number), ("atlas", 7));
    }
}

#[test]
fn check_evidence_is_never_amber() {
    assert_eq!(checks_tone(None), Tone::Failed);
    assert_eq!(checks_tone(Some(&[])), Tone::Quiet);
    for (state, tone) in [
        ("pass", Tone::Passed),
        ("queued", Tone::Checking),
        ("fail", Tone::Failed),
        ("skipped", Tone::Quiet),
    ] {
        assert_eq!(checks_tone(Some(&[run(state)])), tone);
        assert_eq!(state_tone(state), tone);
    }
    let words = ["open", "draft", "merged", "closed"].map(state_tone);
    assert_eq!(words, [Tone::Open, Tone::Quiet, Tone::Passed, Tone::Failed]);
}

#[test]
fn issue_opener_reads_only_that_issue() {
    let events = [
        event("issue.updated", json!({"number": 7})),
        event("issue.opened", json!({"number": 8})),
        event("issue.opened", json!({"number": 7})),
    ];
    assert_eq!(issue_opener(&events, 7).as_deref(), Some("ada"));
    assert_eq!(issue_opener(&events, 9), None);
}

#[test]
fn tab_bar_shrinks_down_grows_up_and_ignores_bounces() {
    let start = TabBar::default();
    let top = start.scrolled(30.0, 900.0);
    assert!(!top.small && top.under);
    let down = top.scrolled(120.0, 900.0);
    assert!(down.small && down.under);
    assert!(down.scrolled(123.0, 900.0).small, "a resting finger");
    let slow = (0..4).fold(down, |bar, step| {
        bar.scrolled(118.0 - 2.0 * f64::from(step), 900.0)
    });
    assert!(!slow.small, "a slow scroll up still counts");
    let bottom = down.scrolled(900.0, 900.0);
    let bounce = bottom.scrolled(960.0, 900.0).scrolled(900.0, 900.0);
    assert!(bottom.small && bounce.small, "a bounce is not a scroll up");
    assert!(!bottom.scrolled(-20.0, 900.0).under);
    assert!(
        !bottom.scrolled(20.0, 900.0).small,
        "full size near the top"
    );
}

fn luminance(color: RgbaColor) -> f64 {
    let channel = |shift: u32| {
        let v = f64::from((color.rgb >> shift) & 0xff) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn contrast(a: RgbaColor, b: RgbaColor) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn graphite() -> [Palette; 2] {
    [SchemeChoice::CleanDark, SchemeChoice::CleanLight].map(|c| Palette::resolve(c, false))
}

#[test]
fn text_and_icons_are_legible_on_the_page_and_on_cards() {
    for p in graphite() {
        let tones = Tone::ALL.map(|tone| p.tone(tone));
        let text = [p.fg, p.mute, p.accent, p.link, p.merged, p.info];
        for ground in [p.bg, p.card, p.raised_top, p.raised_bottom] {
            assert_eq!(ground.alpha, 0xff);
            for ink in tones.iter().chain(&text) {
                let ratio = contrast(*ink, ground);
                assert!(
                    ratio >= 4.5,
                    "{} on {}: {ratio:.2}",
                    ink.to_css(),
                    ground.to_css()
                );
            }
        }
        assert!(contrast(p.bg, p.accent) >= 4.5, "primary button");
    }
}

#[test]
fn code_is_legible_on_every_diff_line() {
    for p in graphite() {
        let code = [
            p.fg,
            p.syn_keyword,
            p.syn_type,
            p.syn_string,
            p.syn_comment,
            p.syn_number,
            p.syn_macro,
        ];
        let marks = [p.add_bg, p.add_em_bg, p.del_bg, p.del_em_bg, p.hl_bg];
        for ground in marks
            .into_iter()
            .chain([p.bg, p.card, p.raised_top, p.raised_bottom])
        {
            assert_eq!(ground.alpha, 0xff);
            for ink in code {
                let ratio = contrast(ink, ground);
                assert!(
                    ratio >= 4.5,
                    "{} on {}: {ratio:.2}",
                    ink.to_css(),
                    ground.to_css()
                );
            }
        }
    }
}

#[test]
fn each_tone_has_its_own_color_and_class() {
    for p in graphite() {
        for (i, a) in Tone::ALL.iter().enumerate() {
            for b in Tone::ALL.iter().skip(i + 1) {
                assert_ne!(p.tone(*a), p.tone(*b));
                assert_ne!(a.css_class(), b.css_class());
            }
        }
        for slot in 0..6 {
            assert_ne!(p.stat_color(slot), p.needs_you);
        }
    }
}

#[test]
fn first_paint_styles_match_the_palette() {
    let css = include_str!("../../../../dist/@/app.css");
    for p in graphite() {
        for (name, value) in depth_css(p.is_dark) {
            assert!(css.contains(&format!("{name}:{value}")), "{name}:{value}");
        }
    }
    for tone in Tone::ALL {
        assert!(
            css.contains(&format!(".{}{{", tone.css_class())),
            "{tone:?}"
        );
    }
}
