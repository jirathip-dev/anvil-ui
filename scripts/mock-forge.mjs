// Synthetic API for layout and behavior tests. Never contact a running forge.
import {readFileSync} from 'node:fs';
export const fixture = JSON.parse(readFileSync(new URL('../design/forge.json',import.meta.url),'utf8'));
export const repo = "atlas";
export const guide = [
  '# <img src="../art/logo.svg" width="48" height="48" alt=""> Guide',
  "Inline ![mark](mark.svg) text",
  '<img src="missing.svg" alt="missing alt">',
  "![photo alt](photo.png)",
  "![huge alt](huge.svg)",
  "![broken alt](broken.svg)",
  "![outside alt](https://outside.test/a.svg)",
  '<img src="missing.svg" alt="">',
  "[![linked](mark.svg)](https://example.com)",
].join("\n\n");
const art = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2000 1000"><rect width="2000" height="1000" fill="#c33"/>
<image href="https://outside.test/b.png" width="9" height="9"/><script>parent.hacked=true</script></svg>`;
const docs = {"docs/guide.md":guide,"art/logo.svg":art,"docs/mark.svg":art,"docs/broken.svg":"<svg><g></svg>","docs/huge.svg":"<svg>"+" ".repeat(600000)+"</svg>"};
const now = () => Math.floor(Date.now()/1000);

export function reply(url,state={}){
  const time=state.now??now(), path=decodeURIComponent(url.pathname.slice('/api/v1'.length));
  if(path==='/health')return {ok:true,service:"anvil",version:"dev",features:state.features??["repos","issues","prs","checks","stream","events","stats","browse","protection","failing_prs"]};
  if(path==='/repos')return state.empty ? [] : [...fixture.repos.map(r=>r.name===repo&&state.default?{...r,default_branch:state.default}:r),
    ...Array.from({length:state.moreRepos??0},(_,i)=>({...fixture.repos[1],name:'more-'+i}))];
  const prs=fixture.prs.map((p,i)=>({...p,head_sha:(i===0&&state.head)||(p.state!=="open"&&state.closedHead)||p.head_sha,created_at:time-9000-i*2100,updated_at:time-220-i*600}));
  const issues=fixture.issues.map((p,i)=>({...p,labels:(i===0&&state.issueLabels)||p.labels,body:(i===0&&state.issueBody)||p.body,created_at:time-9000-i*12000,updated_at:time-430-i*800}));
  const checks=sha=>(state.checks??fixture.checks[sha]??[]).map(c=>({...c,repo,sha,updated_at:time-(state.age??7)}));
  if(path==='/prs/failing'){
    const failed=sha=>checks(sha).filter(c=>c.state==='fail').length;
    const found=prs.filter(p=>p.state==='open'&&!p.draft&&failed(p.head_sha)).map(p=>({repo,number:p.number,title:p.title,
      head_branch:p.head_branch,base_branch:p.base_branch,head_sha:p.head_sha,updated_at:p.updated_at,failed_checks:failed(p.head_sha)}));
    if(state.failing===undefined)return state.empty?[]:found;
    return Array.from({length:state.failing},(_,i)=>({...found[0],repo:state.failingRepo??fixture.repos[i%fixture.repos.length].name,number:13+i,updated_at:found[0].updated_at-i*600}));
  }
  if(path==='/events')return state.empty?[]:fixture.events.map((e,i)=>({...e,repo,actor:'dev',ts:time-i*117-10,seq:80-i}));
  const [, ,name,kind,id,extra]=path.split('/');
  const sha=prs[0].head_sha, base=prs[1].head_sha;
  const search={query:url.searchParams.get('q')??'cache',matches:[{repo,path:"src/cache.rs",line:3,text:"pub fn cache_size() -> usize {"}],
    files:[{repo,path:"src/cache.rs"}],truncated:false};
  if(path==='/search')return {...search,repos_searched:4,repos_failed:[]};
  if(!name)return null;
  const ref={ref:'staging',commit:state.head??sha};
  const commit=(x,hash,i)=>({sha:hash,short_sha:hash.slice(0,7),parents:[base],author_name:"Alex",author_email:"alex@example.invalid",
    author_time:time-i*1260-650,committer_name:"Alex",committer_email:"alex@example.invalid",committer_time:time-i*1260-650,
    summary:x,body:'Preserve the latest valid snapshot.\n\nSee #7 for the discussion.'});
  const commits=prs.slice(0,3).map((p,i)=>commit(p.title,p.head_sha,i));
  const files=[{path:"src/cache.rs",status:"M",additions:2,deletions:1,binary:false}];
  const changes={files,diff:fixture.diff,stats:{files_changed:1,additions:2,deletions:1},diff_truncated:false};
  if(extra==='comments')return state.comments??[{id:101,repo,number:Number(id),author:"Kai",body:"Looks good. Please keep the `usize` return type.",created_at:time-620}];
  const open=url.searchParams.get('open')==='true';
  if(kind==='prs'&&extra==='diff')return {diff:fixture.diff};
  if(kind==='issues'||kind==='prs'){
    const items=kind==='prs'?prs:issues;
    if(id)return items.find(it=>it.number===Number(id))??null;
    return state.empty?[]:items.filter(it=>!open||it.state==='open');
  }
  if(kind==='checks')return checks(id);
  const at=name=>name==='main'?{ref:name,commit:base}:{};
  if(kind==='branches')return ['staging','main','feature/cache','fix/ordering',...(state.pushed??[])].map((name,i)=>({name,sha:i===0?sha:base,
    default:name===(state.default??'staging'),ahead:[0,0,2,1][i]??0,behind:i===1?3:0,summary:commits[i%3].summary,author:'Alex',timestamp:time-i*680}));
  if(kind==='tree'){
    const sub=path.endsWith('/src');
    return {...ref,...at(id),path:sub?"src":"",sha,entries:(sub?['cache.rs','lib.rs']:['src','tests','Cargo.toml','README.md']).map(filename=>{
      const dir=!filename.includes('.');
      return {name:filename,path:sub?"src/"+filename:filename,kind:dir?"tree":"blob",mode:dir?"040000":"100644",size:dir?null:820,sha};
    }),readme:sub?null:{name:"README.md",path:"README.md",content:"# Atlas\n\nA small **local index** for build reports. See #7.\n\n```sh\ncargo test --lib\n```"}};
  }
  if(kind==='blob'){
    const file=Object.keys(docs).find(name=>path.endsWith('/'+name));
    const plain={...ref,ref:'feature/cache',path:file,name:file?.split('/').pop(),sha,size:docs[file]?.length,binary:false,too_large:false,lines:9,content:docs[file]};
    if(file)return plain;
    if(path.endsWith('.png'))return {...plain,binary:true,content:null};
    if(path.endsWith('/missing.svg'))return null;
  }
  if(kind==='blob')return {...ref,path:"src/cache.rs",name:"cache.rs",sha,size:198,binary:false,too_large:false,lines:6,content:fixture.source};
  if(kind==='commits')return {...ref,...at(id),commits,has_more:false};
  if(kind==='commit')return {...changes,...(commits.find(c=>c.sha===id)??commits[0])};
  if(kind==='compare')return {...changes,base:'main',head:'staging',base_sha:base,head_sha:sha,merge_base:base,three_dot:true,ahead_by:3,behind_by:0,commits};
  if(kind==='search')return {...ref,...search,repo};
  if(kind==='protection')return {repo,protected_branches:['main','staging'],require_checks:['build'],owner_token_set:false,reject_co_authored_by:true,updated_at:time-2400};
  const tip={...ref,...at(id??state.default)};
  if(kind==='stats')return {...ref,...tip,cached:true,computed_at:time-60,version:1,commit_time:time-510,files:31,skipped_files:0,
    loc:{prod_loc:3820,test_loc:1417,docs_loc:220,config_loc:94,total_loc:5551,test_pct:25.5},
    languages:[{language:"Rust",files:25,loc:5237,bytes:173128,loc_pct:94.3,bytes_pct:93},{language:'Markdown',files:6,loc:314,bytes:12753,loc_pct:5.7,bytes_pct:7}],
    largest_files:[{path:"src/cache.rs",language:"Rust",loc:340,prod_loc:280,test_loc:60}],hotspots_14d:[{path:"src/cache.rs",commits:8,last_commit_time:time-510}],
    gatekeeper:{ratchets:[],baselines:[]},checks:{state:"running",total:2,passed:1,failed:0,skipped:0,pending:1,runs:checks(tip.commit)}};
  return null;
}
