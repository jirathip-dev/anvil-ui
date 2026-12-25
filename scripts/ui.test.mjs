import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {test} from "node:test";
import {checkAdapters,core,web,gpui,swift,ffi} from "./parity.mjs";
import {design} from "./design.mjs";
import {fixture,reply} from "./mock-forge.mjs";

const lightness=hex=>hex.match(/../g).map(v=>parseInt(v,16)/255)
  .map(v=>v<=0.04045?v/12.92:((v+0.055)/1.055)**2.4)
  .reduce((sum,v,i)=>sum+v*[.2126,.7152,.0722][i],0);
for(const mode of ['dark','light']){
  const palette=design[mode];
  for(const role of ['text','muted','reference','role','model','success','warning','error']){
    for(const base of ['background','surface','code']){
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
  [core+"theme.rs","syn_number: seed.warn","syn_number: seed.mute"],
  [web+"components.rs","<i></i><i></i><i></i>","<i></i>"],
  ["dist/@/app.css","prefers-reduced-motion:no-preference","prefers-reduced-motion:reduce"],
  ["dist/@/app.css",".syn-keyword{color:var(--p)}",".syn-keyword{color:var(--mute)}"],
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
  [swift+"Store/AnvilAppStore.swift","liveRefresh.request()","true"],
  [gpui+"code.rs","source: MdSource::File","source: MdSource::Discussion"],
  [swift+"Views/CodeBrowserView.swift","source: .file","source: .discussion"],
  [gpui+"prs.rs","pr_timeline_entries(","local_timeline("],
  ["crates/anvil-desktop/src/model/pulls.rs","::pr_timeline(","::other_events("],
  ["crates/anvil-desktop/src/model/pulls.rs","UpdatePrRequest::from_edits(","local_edit("],
  ["crates/anvil-desktop/src/model/pulls.rs","PR_TIMELINE_EVENT_LIMIT","100"],
  [swift+"Views/PullRequestDetailView.swift","validatePrEdit(","localEdit("],
  [swift+"Views/PullRequestDetailView.swift","pullTimeline(","localTimeline("],
  [web+"views/pr.rs","check_warning(","assumeGreen("],
  [gpui+"meta.rs","stats_slot(state, repo, git_ref)","stats_slot(state, repo, None)"],
  [gpui+"style.rs","cx.reduce_motion()","false"],
  [gpui+"pr_editor.rs","pr_create_request(","local_parse("],
  [swift+"Theme/Syntax.swift","case .number: amber","case .number: mute"],
  [swift+"Views/DiffViewerView.swift","palette.source(","plain("],
  [swift+"Theme/AnvilComponents.swift","checkIsActive(","guessActive("],
  [ffi+"markdown.rs","parse_markdown(","local_parser("],
  [web+"views/prs.rs","check_caption(","local_caption("],
  [gpui+"issues.rs","label_caption(","local_labels("],
  [swift+"Views/PullRequestsView.swift","checkCaption(","localCaption("],
  [web+"components.rs","svg.data_url()","svg.source()"],
  [web+"components.rs",".at_commit(fctx.commit)",""],
  [swift+"Theme/Markdown.swift","commit: pr.headSha","commit: nil"],
  [swift+"Theme/MarkdownImage.swift","allowsContentJavaScript = false","allowsContentJavaScript = true"],
  [swift+"Views/SheetEdits.swift","interactiveDismissDisabled(","allowSwipe("],
  [core+"http.rs","pr.require_head(expected_head)?;",""],
  [web+"views/sheets.rs","pr_number, &head_sha,","pr_number, &live_sha,"],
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
