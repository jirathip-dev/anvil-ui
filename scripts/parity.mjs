// Keep the adapters wired to the tested Rust behavior. Layout is reviewed in native captures.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {design} from "./design.mjs";
const read=file=>readFileSync(file,"utf8");
export const swift="apple/AnvilUI/Sources/AnvilUI/";
export const gpui="crates/anvil-desktop/src/ui/";
export const core="crates/anvil-client/src/";
export const web="crates/anvil-web/src/";
export const ffi="crates/anvil-ffi/src/";

export function checkAdapters(source=read) {
  const src=file=>source(file).replace(/^\s*\/\/.*$/gm,"").split(/#\[cfg\(test\)\]\s*mod\s+tests\b/)[0];
  const needs=(file,...rules)=>{
    const text=src(file);
    for(const rule of rules)assert.match(text,rule,file+" missing "+rule);
    return text;
  };
  const theme=needs(core+"theme.rs",/syn_keyword: seed\.merged/,/syn_type: seed\.info/);
  const ui=needs(swift+"Theme/AnvilComponents.swift",/checkIsActive\(/,/pullDisplayState\(/,
                 /accessibilityReduceMotion/,/phase == \.active/,/paused: reduce/);
  const desktop=needs(gpui+"style.rs",/cx\.reduce_motion\(\)/,/presentation::BAR_CYCLE_MS/);
  const wasm=needs(web+"components.rs",/check_active\(/,/ConnectionState::Live/,/STALE_SECONDS/,
                   /highlight::code_runs\(/,/render_source\(anvil_client::SyntaxLang/);
  const contract=src(core+"presentation.rs");
  const {space,activity}=design;
  const literal=key=>new RegExp("\\b"+key+":?\\s*\\w*\\s*=\\s*([\\d.]+)");
  const css=source("dist/@/app.css");
  for(const [name,property,value] of [
    ["ROW_SPACE","row",space.row],["INLINE_SPACE","inline",space.inline],
    ["SHEET_SPACE","sheet",space.sheet],["BAR_CYCLE_MS","cycleMilliseconds",activity.cycleMs],
  ]){
    assert.equal(Number(contract.match(literal(name))?.[1]),value,"Rust "+name);
    assert.equal(Number(ui.match(literal(property))?.[1]),value,"Swift "+property);
  }
  assert.equal(Number(contract.match(literal("STALE_SECONDS"))?.[1]),activity.staleSeconds);
  assert.equal(wasm.match(/class="working"[^>]*>(.*?)<\/span>/)?.[1].match(/<i>/g)?.length,activity.bars,"Web activity bars");
  assert.equal(Number(ui.match(/ForEach\(0\.\.<(\d+), id: \\\.self\) \{ i in\s*let wave/)?.[1]),activity.bars,"iOS activity bars");
  assert.equal(desktop.match(/\[(0\.0_f32,[\d.,\s]+)\]\s*\.into_iter\(\)/)?.[1].split(",").length,activity.bars,"GPUI activity bars");
  assert.match(css,/@media\(prefers-reduced-motion:no-preference\)\{\s*\.working i\{animation:bars var\(--cycle\)/);
  const syntax=needs(swift+"Theme/Syntax.swift",/syntaxRuns\(/,/run\.emphasized/);
  const ink={role:["p","merged","purple"],model:["c","info","cyan"],success:["g","ok","green"],
             muted:["mute","mute","mute"],warning:["a","warn","amber"],reference:["link","link","link"]};
  for(const [kind,role] of Object.entries({keyword:"keyword",type:"typeName",string:"literal",comment:"comment",number:"number",macro:"macro"})){
    const [cssVar,rust,apple]=ink[design.syntax[kind]];
    assert(css.includes(".syn-"+kind+"{color:var(--"+cssVar+")}"),"web "+kind);
    assert(theme.includes("syn_"+kind+": seed."+rust),"GPUI "+kind);
    assert(syntax.includes("case ."+role+": "+apple),"iOS "+kind);
  }
  needs(gpui+"meta.rs",/stats_slot\(state, repo, git_ref\)/);
  needs("crates/anvil-desktop/src/model/backend/routes.rs",/stats_ref\(s, repo, git_ref\)/,/\.confirm_code\(/,/PR_TIMELINE_EVENT_LIMIT/);
  needs(gpui+"style.rs",/presentation::INLINE_SPACE/,/presentation::ROW_SPACE/);
  needs(gpui+"sheets.rs",/presentation::SHEET_SPACE/,/PullEditor/);
  needs(gpui+"prs.rs",/check_active\(/,/\.display_state\(\)/,/check_note\(/,/check_warning\(/,/pr_timeline_entries\(/,/open_pull_editor\(/,/render_pr_checks/,/ChecksView::of\(/);
  needs(gpui+"pr_editor.rs",/pr_create_request\(/,/pr_edit_request\(/,/\.create_pr\(/,/\.update_pr\(/);
  needs("crates/anvil-desktop/src/model/pulls.rs",/CreatePrRequest::from_fields\(/,/UpdatePrRequest::from_edits\(/,
        /::pr_timeline\(/,/PR_TIMELINE_EVENT_LIMIT/,/effective_server_url\(\)/);
  needs("crates/anvil-desktop/src/model/backend.rs",/self\.runtime\.spawn\(fut\)/);
  needs(web+"views/pr_new.rs",/CreatePrRequest::from_fields\(/,/\.create_pr\(/);
  needs(web+"views/pr.rs",/can_request_merge\(/,/\.display_state\(\)/,/check_note\(/,/check_warning\(/,/\bpr_timeline\(/,/Working runs=/,/\.update_pr\(/,/UpdatePrRequest::from_edits\(/,/PR_TIMELINE_EVENT_LIMIT/);
  needs(web+"views/code.rs",/render_source\(/);
  needs(web+"live.rs",/live\.run\(/,/\.idle\(\)/,/SavedServer::decode\(/,/\.until_known\(/,/\.follow_branches\(/);
  for(const [view,times] of [["code",1],["commits",1],["stats",2]]){
    assert.equal(src(web+"views/"+view+".rs").match(/\.follow_default\(/g)?.length,times,"web "+view+" must follow the live default branch");
  }
  needs(web+"views/repos.rs",/SAVED_LIST_NOTE/);
  needs(web+"views/stats.rs",/\.stats_changed\(/);
  needs("crates/anvil-desktop/src/model/backend.rs",/live\.run\(/,/loads\.idle\(\)/,/store\.restore\(/,/\.open_checks\(\)/,/\.recheck_pause\(/);
  needs(gpui+"repos.rs",/SAVED_LIST_NOTE/);
  needs(ffi+"lib.rs",/SAVED_LIST_NOTE/);
  needs(swift+"Store/AnvilAppStore.swift",/liveRefresh\.request\(\)/,/liveRefresh\.finish\(\)/,/\.restore\(saved:/,/case \.unknown: await client\.recheckPause\(/);
  needs(swift+"Views/ReposView.swift",/savedListNote\(\)/);
  needs(swift+"Views/StatsView.swift",/\.statsChanged\(/);
  for(const [view,times] of [["CodeBrowserView",2],["CommitsView",1],["BranchesCompareView",2]]){
    assert.equal(src(swift+"Views/"+view+".swift").match(/\.hasMoved\(/g)?.length,times,view+" must reload only when its branch moved");
  }
  for(const [view,times] of [["code",2],["commits",3],["stats",1]]){
    assert.equal(src(web+"views/"+view+".rs").match(/\.has_moved\(/g)?.length,times,"web "+view+" must reload only when its branch moved");
  }
  for(const [view,file] of [[web+"views/code.rs",/MdSource::File/g],[gpui+"code.rs",/MdSource::File/g],[swift+"Views/CodeBrowserView.swift",/source: \.file/g]]){
    assert.equal(src(view).match(file)?.length,2,view+" must render the README and Markdown files as files");
  }
  assert.match(css,/\.md :is\(p,li\)\{white-space:pre-line\}/,"web must show deliberate Markdown breaks");
  needs(ffi+"helpers.rs",/pr_timeline_for_head\(/,/code_runs\(/,/check_active\(/,/check_note\(/,/CreatePrRequest::from_fields\(/,/UpdatePrRequest::from_edits\(/);
  needs(ffi+"markdown.rs",/parse_markdown\(/,/Route::from_md_link\(/,/display::\{/);
  needs(ffi+"helpers.rs",/check_caption\(/,/label_caption\(/);
  needs(web+"components.rs",/display::\{/,/fn WorkRow\(/,/span\.emphasis\.bold/);
  needs(web+"views/prs.rs",/check_caption\(/,/<WorkRow /);
  needs(web+"views/issues.rs",/label_caption\(/,/<WorkRow /);
  needs(gpui+"markdown.rs",/display::\{/,/InteractiveText::new/,/span\.emphasis\.bold/);
  needs(core+"http.rs",/SvgImage::try_from\(/);
  needs(web+"components.rs",/\.get_image\(/,/svg\.data_url\(\)/,/on:error=/,/\.at_commit\(fctx\.commit\)/);
  needs(web+"views/pr.rs",/commit=head_sha/);
  needs(gpui+"images.rs",/\.load_image\(/,/svg\.drawn_size\(/);
  needs(ffi+"client.rs",/client\.get_image\(/);
  needs(swift+"Theme/MarkdownImage.swift",/allowsContentJavaScript = false/,/default-src 'none'/);
  needs(swift+"Theme/Markdown.swift",/drawImage\(/,/gitRef: pr\.headBranch, commit: pr\.headSha/,/defaultBranch/);
  needs(swift+"Views/IssueDetailView.swift",/markdownScope\(repo: repo, navigate: onNavigate\)/);
  needs(swift+"Views/DiffViewerView.swift",/MarkdownBlockView\(comment\.body, scope: scope\)/);
  needs(gpui+"prs.rs",/check_caption\(/,/work_title\(/);
  needs(gpui+"issues.rs",/label_caption\(/,/work_title\(/);
  needs(swift+"Views/PullRequestsView.swift",/WorkRow\(/,/checkCaption\(/);
  needs(swift+"Views/IssuesView.swift",/WorkRow\(/,/labelCaption\(/);
  needs(swift+"Views/SheetEdits.swift",/interactiveDismissDisabled\(/,/presentationControllerDidAttemptToDismiss/);
  needs(swift+"Views/PullRequestsView.swift",/validatePrForm\(/,/CheckActivity\(/,/Metrics\.row/,/Metrics\.inline/);
  needs(swift+"Views/PullRequestDetailView.swift",/pullTimeline\(/,/Metrics\.sheet/,/checkStatusNote\(/,/CheckActivity\(/,/pr\.displayState == "draft"/,/pr\.displayState == "open"/,/validatePrEdit\(/,/markdownScope\(pr: pr, navigate: onNavigate\)/);
  needs(swift+"Views/DiffViewerView.swift",/palette\.source\(line\.text,/);
  needs(swift+"Views/CodeBrowserView.swift",/palette\.source\(/);
  needs(swift+"Theme/Markdown.swift",/markdownBlocks\(/,/palette\.source\(/);
  needs(core+"http.rs",/pr\.require_head\(expected_head\)/,/merge-reviewed/);
  needs(web+"views/sheets.rs",/\.merge_pr\(&repo, pr_number, &head_sha, /,/ClientError::HeadChanged/,/"load new commits"/);
  needs(gpui+"mod.rs",/\.merge_pr\(&repo, number, &pinned\.head_sha, /);
  needs(gpui+"sheets.rs",/pinned\.head_moved/,/"load new commits"/);
  needs(swift+"Store/AnvilAppStore.swift",/expectedHead: target\.pr\.headSha/,/FfiError\.HeadChanged/);
  needs(swift+"Views/PullRequestDetailView.swift",/sheet\(item: \$mergeTarget\)/,/store\.merge\(target,/,/"Load new commits"/);
  needs(core+"http.rs",/require_ready_for_merge\(/,/req\.validate\(\)/,/patch\.validated\(\)/);
  assert.doesNotMatch(src(swift+"Views/PullRequestsView.swift"),/currentRef: \w+\.isEmpty \?/,"branch placeholder passed as a value");
  needs(swift+"AnvilRootView.swift",/Button\("Search", action: openSearch\)\s*\.keyboardShortcut\("k", modifiers: \.command\)/);
  assert.doesNotMatch(src(swift+"AnvilRootView.swift"),/navigationTitle\("Anvil"\)/);
  assert.doesNotMatch(src(web+"app.rs"),/class="brand"/);
  assert.doesNotMatch(src(gpui+"shell.rs"),/\.child\("[Aa]nvil"\)/);
}
