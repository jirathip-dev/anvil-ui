import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {test} from "node:test";
import {checkAdapters,core,web,gpui,swift,ffi} from "./parity.mjs";
import {design} from "./design.mjs";
import {checkTextOpacity} from "./check-ui.mjs";
import {fixture,reply} from "./mock-forge.mjs";

const lightness=hex=>hex.match(/../g).map(v=>parseInt(v,16)/255)
  .map(v=>v<=0.04045?v/12.92:((v+0.055)/1.055)**2.4)
  .reduce((sum,v,i)=>sum+v*[.2126,.7152,.0722][i],0);
for(const mode of ['dark','light']){
  const palette=design[mode];
  const marks=['muted','building','checking','success','error'];
  const code=['text','muted','codeKeyword','codeType','codeString','codeNumber','codeMacro'];
  const cards=['background','surface','code','raisedTop','raisedBottom'];
  const lines=['addLine','addMark','delLine','delMark'];
  for(const [roles,bases] of [
    [['text','reference','role','model','warning','technical',...marks],cards],
    [code,[...cards,...lines]],[marks,['addLine','delLine']],
  ])for(const role of roles){
    for(const base of bases){
      test(mode+' '+role+' legible on '+base,()=>{
        const a=lightness(palette[role]),b=lightness(palette[base]);
        assert((Math.max(a,b)+.05)/(Math.min(a,b)+.05)>=4.5,role+' has insufficient contrast');
      });
    }
  }
}
test("all clients use shared presentation behavior and syntax roles",()=>checkAdapters());
for(const [file,before,after] of [
  [core+"presentation.rs","STALE_SECONDS: i64 = 45","STALE_SECONDS: i64 = 46"],
  [core+"theme.rs","syn_number: RgbaColor::rgb(0x00eb_bd7d)","syn_number: RgbaColor::rgb(0x00eb_bd7e)"],
  [web+"marks.rs","<i></i><i></i><i></i>","<i></i>"],
  ["dist/@/app.css","prefers-reduced-motion:no-preference","prefers-reduced-motion:reduce"],
  ["dist/@/app.css",".syn-keyword{color:var(--kw)}",".syn-keyword{color:var(--mute)}"],
  ["dist/@/app.css",".md :is(p,li){white-space:pre-line}",""],
  [web+"views/code.rs","source: MdSource::File","source: MdSource::Discussion"],
  [web+"live.rs","loads().idle()","loads().begin()"],
  [web+"views/code.rs",".has_moved(",".get_blob("],
  [web+"views/code.rs",".follow_default(",".read_default("],
  [web+"live.rs",".until_known(",".ask_once("],
  [web+"live.rs",".follow_branches(",".list_branches("],
  ["crates/anvil-desktop/src/model/backend.rs",".open_checks()",".subscribe()"],
  [swift+"Store/AnvilAppStore.swift","case .unknown: await client.recheckPause(","case .unknown: skip("],
  [web+"views/stats.rs",".stats_changed(",".has_moved("],
  ["crates/anvil-desktop/src/model/backend/routes.rs",".confirm_code(",".has_moved("],
  [swift+"Views/CommitsView.swift",".hasMoved(",".getCommit("],
  [swift+"Store/AnvilAppStore.swift","liveRefresh.request(update: update)","true"],
  [gpui+"code.rs","source: MdSource::File","source: MdSource::Discussion"],
  [swift+"Views/CodeBrowserView.swift","source: .file","source: .discussion"],
  [gpui+"prs.rs","pr_timeline_entries(","local_timeline("],
  ["crates/anvil-desktop/src/model/pulls.rs","::pr_timeline(","::other_events("],
  ["crates/anvil-desktop/src/model/pulls.rs","UpdatePrRequest::from_edits(","local_edit("],
  ["crates/anvil-desktop/src/model/pulls.rs","PR_TIMELINE_EVENT_LIMIT","100"],
  [swift+"Views/PullRequestDetailView.swift","validatePrEdit(","localEdit("],
  [swift+"Views/PullRequestDetailView.swift","pullTimeline(","localTimeline("],
  [web+"views/pr.rs","checks_tone(","assume_green("],
  [gpui+"meta.rs","stats_slot(state, repo, git_ref)","stats_slot(state, repo, None)"],
  [gpui+"style.rs","cx.reduce_motion()","false"],
  [gpui+"pr_editor.rs","pr_create_request(","local_parse("],
  [swift+"Theme/Syntax.swift","case .number: codeNumber","case .number: mute"],
  [swift+"Views/DiffViewerView.swift","palette.source(","plain("],
  [swift+"Theme/StateMark.swift","checkIsActive(","guessActive("],
  [ffi+"markdown.rs","parse_markdown(","local_parser("],
  [web+"marks.rs","look::checks_mark(","local_mark("],
  [gpui+"issues.rs","label_caption(","local_labels("],
  [swift+"Views/PullRequestsView.swift","pullMark(","localMark("],
  [web+"views/events.rs","event_row(","local_row("],
  [web+"views/needs_look.rs","needs_look(pulls","local_rows(pulls"],
  [gpui+"needs_look.rs","state.failing_prs.error","state.repos.error"],
  [swift+"Views/NeedsLookSection.swift","failing.problem","nil"],
  [gpui+"repos.rs","event_row(","local_row("],
  [swift+"Views/EventsView.swift","activityRow(","localRow("],
  [swift+"Theme/StateMark.swift",".accessibilityLabel(mark.label)",""],
  [gpui+"soft.rs","look::raised(","local_shadow("],
  ["dist/@/app.css",".st-need{color:var(--a)}",".st-need,.st-check{color:var(--a)}"],
  ["dist/@/app.css",".btn:not(.primary,:active):hover",".btn:not(.primary):hover"],
  ["dist/@/app.css",":not(.primary,.tool,.lc,:active):hover",":not(.primary,.tool,.lc):hover"],
  ["dist/@/app.css","button.tool:not(:active):hover","button.tool:hover"],
  ["dist/@/app.css","button.tool:active{background:var(--l)}",""],
  [web+"components.rs","svg.data_url()","svg.source()"],
  [web+"components.rs",".at_commit(fctx.commit)",""],
  [swift+"Theme/Markdown.swift","commit: pr.headSha","commit: nil"],
  [swift+"Theme/MarkdownImage.swift","allowsContentJavaScript = false","allowsContentJavaScript = true"],
  [swift+"Views/SheetEdits.swift","interactiveDismissDisabled(","allowSwipe("],
  [core+"http.rs","pr.require_head(expected_head)?;",""],
  [web+"views/sheets.rs","pr_number, &head_sha,","pr_number, &live_sha,"],
  [gpui+"sheets.rs",'"discard", label, palette, false, false, false','"discard", label, palette, false, true, false'],
  [gpui+"prs.rs","checks.evidence()","local_note(checks)"],
  [gpui+"prs.rs","pr.checks_running(","any_running("],
  [web+"views/prs.rs","checks=runs open=open","checks=runs open=true"],
  [web+"views/sheets.rs","match state_tone(&run.state)","match local_tone(&run.state)"],
  [swift+"Views/IssueDetailView.swift","StatePill.forIssue(","StatePill.forState("],
  [swift+"Theme/HeadChecks.swift","self == .loading ? .quiet : checksTone(","checksTone("],
  [swift+"Theme/HeadChecks.swift",".liveLoad(store, id: sha, load: load)",""],
  [swift+"Views/BranchesCompareView.swift","ConfirmChecks(store: store,","CheckSummary(store: store,"],
  [swift+"Views/PullRequestDetailView.swift","checks: headChecks)","checks: .unavailable)"],
  [swift+"Views/PullRequestsView.swift","Text(detail).font(.caption).foregroundStyle(palette.mute)","Text(detail).font(.caption).foregroundStyle(palette.red)"],
  [gpui+"issues.rs","palette,\n                false,\n                true,\n                !can_submit","palette,\n                can_submit,\n                false,\n                !can_submit"],
  [gpui+"sheets.rs","palette,\n                false,\n                true,\n                false","palette,\n                true,\n                false,\n                false"],
  [web+"views/issue_new.rs",'data-submit="1" class="primary"','data-submit="1"'],
  [gpui+"mod.rs","&pinned.head_sha","&live_head"],
  [swift+"Store/AnvilAppStore.swift","expectedHead: target.pr.headSha","expectedHead: liveHead"],
  [swift+"Views/PullRequestDetailView.swift",".sheet(item: $mergeTarget)",".sheet(isPresented: $showMergeSheet)"]
]){
  test("reject drift in "+file+" · "+before,()=>{
    const original=readFileSync(file,"utf8");
    assert(original.includes(before));
    assert.throws(()=>checkAdapters(path=>path===file?original.replaceAll(before,after):readFileSync(path,"utf8")),assert.AssertionError);
  });
}
test("readable text keeps its full strength",()=>{
  const css=readFileSync("dist/@/app.css","utf8");
  assert.deepEqual(checkTextOpacity(css),[]);
  for(const rule of ["td.ln{color:var(--mute);opacity:.8}",".primary:hover{opacity:.88}","@media (hover:none){td.ln{opacity:80%}}",
    "td.ln{opacity:var(--soft)}","@keyframes blink{50%{opacity:.5}}","button[disabled],td.ln{opacity:.6}"])
    assert.equal(checkTextOpacity(css+rule).length,1,rule);
  assert.deepEqual(checkTextOpacity(css+"td.ln{opacity:0}tr:hover td.ln{opacity:1}"),[]);
});
test("synthetic forge covers active, failed, draft, closed and merged PRs",()=>{
  const get=(path,state)=>reply(new URL("https://forge.test/api/v1/repos/atlas/"+path),state);
  assert.equal(get("prs/12").draft,true);
  assert.deepEqual(get("prs?open=true").map(p=>p.number),[14,13,12,11]);
  assert.deepEqual(get("prs/10").state,"merged");
  assert.deepEqual(get("prs/9").state,"closed");
  assert.equal(get("checks/"+fixture.prs[0].head_sha).some(r=>r.state==="running"),true);
  assert.equal(get("checks/"+fixture.prs[1].head_sha).some(r=>r.state.startsWith("fail")),true);
  assert.deepEqual(get("prs",{empty:true}),[]);
  assert.equal(get("unexpected"),null);
});
