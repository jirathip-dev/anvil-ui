// Run the committed WASM in a browser with isolated responses for every request.
import {createRequire} from "node:module";
import {readFileSync, mkdirSync} from "node:fs";
import assert from "node:assert/strict";
import {reply,fixture} from "./mock-forge.mjs";
import {checkLook} from "./browser-look.mjs";
import {checkNeedsLook} from "./browser-needs-look.mjs";
import {checkLateSupport} from "./browser-late-support.mjs";
const playwright=createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE||"playwright-core");
const [engine="chromium",w="390",colorScheme="dark"]=process.argv.slice(2);
const width=Number(w);
const mobile=width<760;
const browser=await playwright[engine].launch({headless:true});
const page=await browser.newPage({viewport:{width,height:mobile?844:900},isMobile:mobile,hasTouch:mobile,colorScheme,deviceScaleFactor:1});
page.setDefaultTimeout(3500);
const domain="https://forge.test";
const state={writes:[],errors:[],fail:new Set()};
page.on("pageerror",error=>{
  const cutByNavigation=/^\/forge\.test\/.* due to access control checks\.$/.test(error.message);
  if(!cutByNavigation)state.errors.push(error.message);
});
page.on("console",msg=>{if(msg.type()==="error"&&process.env.DEBUG_UI)console.log(msg.text().slice(0,260));});
await page.addInitScript(()=>{
  const send=window.fetch;
  window.fetch=(request,options)=>{
    const hung=sessionStorage.getItem("test.hang"),path=new URL(request.url??request,location.href).pathname;
    return hung&&new RegExp(hung).test(path)?new Promise(()=>{}):send.call(window,request,options);
  };
  window.EventSource=class extends EventTarget {
    constructor(url){
      super();this.url=url;window.stream=this;this.readyState=0;
      queueMicrotask(()=>sessionStorage.getItem("test.refuse")?this.onerror?.(new Event("error")):this.connect());
    }
    connect(){
      this.readyState=1;this.onopen?.(new Event("open"));
      this.dispatchEvent(new MessageEvent("update",{data:"init"}));
    }
    close(){this.readyState=2;}
  };
});
await page.route("**/*",async route=>{
  const req=route.request(),url=new URL(req.url()),p=url.pathname;
  if(url.origin!==domain){state.errors.push("Unexpected origin "+url.origin);return route.abort();}
  if(p.startsWith("/api/v1/")){
    state.gets?.push(p+url.search);
    if(p==="/api/v1/health")await state.health;
    if(state.fail.has(p)){
      const {rounds}=state;
      await rounds?.join();
      await route.fulfill({status:503,json:{error:"Temporarily unavailable"}});
      if(rounds)rounds.refused++;
      return;
    }
    if(req.method()!=="GET"){
      state.writes.push({method:req.method(),path:p,data:req.postDataJSON()});
      if(state.pending)await state.pending;
      const answer=state.answer?.(p);
      if(answer)return route.fulfill(answer);
      if(state.acceptCreation && req.method()==="POST" && p==="/api/v1/repos/atlas/prs"){
        return route.fulfill({status:201,json:{...fixture.prs[0],...req.postDataJSON(),number:14}});
      }
      return route.fulfill({status:409,json:{error:"Fixture is read-only"}});
    }
    if(state.slowBranches&&p.endsWith("/branches"))await new Promise(ok=>setTimeout(ok,state.slowBranches));
    const json=reply(url,state);
    if(json===null){state.errors.push("Missing fixture "+p);return route.fulfill({status:404,json:{error:"Unknown fixture"}});}
    return route.fulfill({json});
  }
  if(p.startsWith("/@/")&&/^\/@\/[a-zA-Z0-9_.-]+(\/[a-zA-Z0-9_.-]+)?$/.test(p)){
    const contentType={js:"application/javascript",css:"text/css",wasm:"application/wasm",png:"image/png",svg:"image/svg+xml",json:"application/json",webmanifest:"application/manifest+json"}[p.split(".").at(-1)];
    return route.fulfill({contentType,body:readFileSync("dist"+p)});
  }
  return route.fulfill({contentType:"text/html",body:readFileSync("dist/index.html")});
});
const pages={
  repos:"/",activity:"/?view=events",search:"/?view=search&q=cache",code:"/atlas/tree/staging",
  folder:"/atlas/tree/staging/src",file:"/atlas/blob/staging/src/cache.rs#L3",prs:"/atlas/pulls",allprs:"/atlas/pulls?all=1",
  pr:"/atlas/pulls/14",files:"/atlas/pulls/14/files",checks:"/atlas/pulls/14/checks",failure:"/atlas/pulls/13/checks",
  draft:"/atlas/pulls/12",merged:"/atlas/pulls/10",closed:"/atlas/pulls/9",
  issues:"/atlas/issues",issue:"/atlas/issues/7",new:"/atlas/issues/new",commits:"/atlas/commits/staging",
  commit:"/atlas/commit/"+fixture.prs[0].head_sha,branches:"/atlas/branches",compare:"/atlas/compare/main...staging",
  stats:"/atlas/stats",protection:"/atlas/settings",localSearch:"/atlas/search?q=cache"
};
const settle=()=>page.evaluate(()=>new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok))));
async function snapshot(name,expectedError=false){
  await settle();
  if(process.env.CAPTURES){
    mkdirSync(process.env.CAPTURES,{recursive:true});
    await page.screenshot({path:process.env.CAPTURES+"/"+engine+width+"-"+colorScheme+"-"+name+".png"});
  }
  const metrics=await page.evaluate(()=>({
    overflow:document.documentElement.scrollWidth-window.innerWidth,
    errors:[...document.querySelectorAll(".err")].filter(e=>e.getClientRects().length).map(e=>e.innerText),
    text:document.querySelector("main")?.innerText.replace(/\s+/g," ").slice(0,100)
  }));
  if(process.env.DEBUG_UI)console.log(name,metrics.overflow,metrics.errors.join(", "),metrics.text);
  if(!process.env.DEBUG_UI){
    assert(metrics.overflow<=1,name+" overflow "+metrics.overflow);
    if(!expectedError)assert.deepEqual(metrics.errors,[],name+" error "+metrics.errors.join(", "));
    assert.deepEqual(state.errors,[]);
  }
}
const visit=async(name,shot=name,expectedError=false)=>{
  await page.goto(domain+pages[name]);
  await page.waitForFunction(()=>document.querySelector("main")?.innerText.trim().length>0);
  await page.waitForLoadState("networkidle");
  await snapshot(shot,expectedError);
};
const button=name=>page.getByRole("button",{name,exact:true});
const sheet=page.locator(".sheet");
const main=()=>page.locator("main").innerText();
const pressEscape=async()=>{
  await page.keyboard.press("Escape");
  await sheet.waitFor({state:"hidden"});
};
async function withConfirmation(action,accept){
  let seen=false;
  page.once("dialog",async dialog=>{
    seen=dialog.type()==="confirm";
    await (accept?dialog.accept():dialog.dismiss());
  });
  await action();
  await settle();
  assert.ok(seen,"Expected a discard confirmation");
}
const outside=()=>page.locator(".scrim").click({position:{x:3,y:4}});
async function checkSheets(){
  await visit("repos");
  await button("Preferences").click();
  await sheet.waitFor();
  await snapshot("prefs");
  for(const choice of ["Light","Dark","System"]){
    await button(choice).click();
    await page.waitForFunction(mode=>document.documentElement.style.colorScheme===mode,
      choice==="System"?colorScheme:choice.toLowerCase());
  }
  await pressEscape();
  await button("Keyboard shortcuts").click();
  await sheet.waitFor();
  await snapshot("help");
  await sheet.locator("h3").click();
  assert.equal(await sheet.count(),1);
  await outside();
  await sheet.waitFor({state:"hidden"});
  await visit("pr");
  assert.match(await main(),/1 check pending/);
  assert.ok(await page.locator(".syn-keyword").count(),"PR Markdown syntax");
  assert.equal(await page.locator(".md strong code").first().textContent(),"snapshot");
  assert(await page.locator("main").evaluate(root =>
    root.querySelector(".card").getBoundingClientRect().top < root.querySelector(".md").getBoundingClientRect().top));
  assert.equal(await page.locator(".working").count(),1,"one signal for current check");
  await button("Quick search").click();
  await page.locator(".sheet.find input").first().fill("cache");
  await page.locator(".sheet.find").getByText("src/cache.rs",{exact:false}).first().waitFor();
  await snapshot("find");
  await pressEscape();
  await page.keyboard.press("m");
  await button("confirm merge").waitFor();
  await snapshot("merge");
  await pressEscape();
  await button("Edit").click();
  await button("save").waitFor();
  await snapshot("editPR");
  await button("cancel").click();
  await visit("issues");
  assert.match(await page.locator(".work").first().innerText(),/bug · cache\s+\+2/);
  await visit("issue");
  assert.match(await main(),/reliability/);
  await button("Edit").click();
  await button("save").waitFor();
  await snapshot("editIssue");
  await visit("files");
  assert.ok(await page.locator(".syn-keyword").count(),"file diff syntax");
  await page.locator("button.lc").first().click();
  await page.getByPlaceholder(/comment on src/).fill("Review this line");
  await snapshot("inline");
  await button("cancel").click();
  if(!mobile){
    await button("split").click();
    assert.ok(await page.locator(".syn-keyword").count(),"split diff syntax");
    await snapshot("split");
    await button("unified").click();
  }
  await visit("compare");
  await button("promote staging → main").click();
  const confirm=button("confirm promote");
  await confirm.waitFor();
  await snapshot("promote");
  assert(await confirm.isDisabled());
  await sheet.locator("input").fill("main ");
  assert(await confirm.isDisabled());
  await sheet.locator("input").fill("main");
  assert(await confirm.isEnabled());
  await withConfirmation(outside,false);
  assert.equal(await sheet.locator("input").inputValue(),"main");
  await withConfirmation(()=>page.keyboard.press("Escape"),true);
  await sheet.waitFor({state:"hidden"});
  await visit("draft");
  assert.match(await main(),/Draft/);
  assert.equal(await button("Merge").count(),0);
  await page.keyboard.press("m");
  await settle();
  assert.equal(await sheet.count(),0,"A shortcut opened merge for a draft");
  await visit("file");
  assert.ok(await page.locator(".syn-keyword").count(),"file syntax");
  assert.ok(await page.locator(".syn-comment").count(),"file comments");
  assert.deepEqual(state.writes,[]);
}
async function checkMergeHead(){
  const [pushed,raced]=["2".repeat(40),"3".repeat(40)];
  const route="/api/v1/repos/atlas/prs/14/merge",confirm=button("confirm merge"),load=button("load new commits");
  const open=async()=>{await button("Merge").click();await confirm.waitFor();};
  const refuse=async name=>{
    await confirm.click();
    await load.waitFor();
    assert.match(await sheet.innerText(),/New commits were pushed.*nothing was merged/);
    assert.equal(await confirm.count(),0);
    await snapshot(name,true);
  };
  const reloaded=()=>page.waitForResponse(res=>res.url().includes("/checks/")).then(res=>res.finished());
  const reload=async head=>{
    const fresh=reloaded();
    await load.click();
    await sheet.waitFor({state:"hidden"});
    await fresh;
    await page.getByText(head.slice(0,7)).first().waitFor({state:"attached"});
  };
  await visit("pr");
  await open();
  state.head=pushed;
  await refuse("headMoved");
  assert.deepEqual(state.writes,[],"A push after opening must stop the merge");
  await reload(pushed);
  await open();
  state.answer=()=>{state.head=raced;return {status:409,json:{error:"PR head changed since review or checks, refresh before merging"}};};
  await refuse("headRaced");
  const reviewed=head=>({method:"POST",path:route+"-reviewed",data:{expected_head:head,actor:"ui"}});
  assert.deepEqual(state.writes,[reviewed(pushed)],"A refusal must not fall back");
  await reload(raced);
  await open();
  state.answer=p=>p===route?{json:{...fixture.prs[0],state:"merged"}}:{status:404,json:{error:"not found"}};
  const fresh=reloaded();
  await confirm.click();
  await sheet.waitFor({state:"hidden"});
  await fresh;
  assert.deepEqual(state.writes.slice(1),[reviewed(raced),{method:"POST",path:route,data:{actor:"ui"}}]);
  delete state.answer;
  delete state.head;
  state.writes.length=0;
}
async function checkMotion(){
  await visit("checks");
  const bars=page.locator(".working i");
  assert.equal(await bars.count(),3);
  await page.emulateMedia({reducedMotion:"reduce"});
  await settle();
  assert(await bars.evaluateAll(nodes=>nodes.every(n=>getComputedStyle(n).animationName==="none")));
  await snapshot("reduceMotion");
  await page.emulateMedia({reducedMotion:"no-preference"});
  await page.evaluate(()=>window.stream.onerror?.(new Event("error")));
  await settle();
  assert.equal(await bars.count(),0,"stale connection");
  state.age=46;
  await visit("checks","stale");
  assert.equal(await bars.count(),0,"expired check");
  delete state.age;
  state.checks=[{name:"queued",state:"pending",summary:"Awaiting runner"}];
  await visit("pr","pending");
  assert.equal(await bars.count(),0,"pending check");
  delete state.checks;
  state.fail.add("/api/v1/repos/atlas/checks/"+fixture.prs[0].head_sha);
  await visit("pr","unavailable",true);
  assert.match(await main(),/Checks unavailable/);
  assert.equal(await bars.count(),0);
  state.fail.clear();
}
async function checkBackGuard(){
  await visit("issues");
  await page.locator(".repo-tabs a").getByText("Issues",{exact:true}).click();
  await settle();
  await page.evaluate(()=>history.back());
  await settle();
  assert.equal(page.url(),domain+pages.issues);
  await page.locator(".repo-tabs a").getByText("PRs",{exact:true}).click();
  await page.waitForURL(domain+pages.prs);
  await button("New PR").click();
  const source=page.getByLabel("Source",{exact:true});
  await source.waitFor();
  await source.selectOption("feature/cache");
  await withConfirmation(()=>page.evaluate(()=>history.back()),false);
  await page.waitForURL(domain+pages.prs);
  await settle();
  assert.equal(page.url(),domain+pages.prs);
  assert.equal(await source.inputValue(),"feature/cache");
  await withConfirmation(()=>page.evaluate(()=>history.back()),true);
  await page.waitForURL(domain+pages.issues);
  await sheet.waitFor({state:"hidden"});
  await page.evaluate(()=>history.forward());
  await page.waitForURL(domain+pages.prs);
  await page.waitForFunction(()=>[...document.querySelectorAll("main .work")].some(row=>/failed/.test(row.innerText)));
  await page.evaluate(()=>history.back());
  await page.waitForURL(domain+pages.issues);
  await page.waitForLoadState("networkidle");
}
async function checkLabelCount(){
  state.issueLabels=["needs-design-review-before-release","performance-regression-investigation","ui","docs"];
  await visit("issues","labels");
  delete state.issueLabels;
  const count=page.locator("main .work .facts .count").first();
  assert.equal(await count.innerText(),"+2");
  const fits=await count.evaluate(el=>{
    const box=el.getBoundingClientRect(),facts=el.parentElement.getBoundingClientRect();
    return el.scrollWidth<=el.clientWidth&&box.right<=facts.right+0.5&&box.width>0;
  });
  assert.ok(fits,"The hidden-label count must stay fully visible");
}
async function checkFragmentBackGuard(){
  await visit("prs");
  for(const hash of ["one","two"]){
    await page.evaluate(next=>{location.hash=next;},hash);
    await page.waitForURL(domain+pages.prs+"#"+hash);
    await settle();
  }
  await button("New PR").click();
  const source=page.getByLabel("Source",{exact:true});
  await source.waitFor();
  await source.selectOption("feature/cache");
  let prompts=0;
  const dismiss=dialog=>{prompts+=1;setTimeout(()=>void dialog.dismiss(),250);};
  page.on("dialog",dismiss);
  await page.evaluate(()=>history.back());
  await page.waitForTimeout(1200);
  await settle();
  page.off("dialog",dismiss);
  assert.equal(prompts,1,"Rejecting Back between fragments must prompt once");
  assert.equal(page.url(),domain+pages.prs+"#two");
  assert.equal(await source.inputValue(),"feature/cache");
  await withConfirmation(()=>page.evaluate(()=>history.back()),true);
  await page.waitForURL(domain+pages.prs+"#one");
  await sheet.waitFor({state:"hidden"});
  await page.waitForFunction(()=>[...document.querySelectorAll("main .work")].some(row=>/failed/.test(row.innerText)));
  await page.waitForLoadState("networkidle");
}
async function checkNewPR(){
  await visit("prs");
  assert.equal(await page.locator("main svg.sb").count(),0);
  assert.match(await page.locator("main .work").nth(1).innerText(),/1 failed/);
  assert.equal(await page.locator(".work .age").count(),await page.locator(".work").count());
  if(mobile){
    await page.getByLabel("More repository views").selectOption("/atlas/branches");
    await page.waitForURL(domain+pages.branches);
    await page.locator(".repo-tabs a").getByText("PRs",{exact:true}).click();
    await page.waitForURL(domain+pages.prs);
  }
  await button("New PR").click();
  const source=page.getByLabel("Source",{exact:true});
  const title=page.getByPlaceholder("Title",{exact:true});
  const linked=page.getByPlaceholder("Linked issue # (optional)");
  const create=button("Create PR");
  await source.waitFor();
  assert.equal(await source.inputValue(),"");
  assert.equal(await page.getByLabel("Target",{exact:true}).inputValue(),"staging");
  assert(await create.isDisabled());
  await snapshot("newpr");
  await title.fill("Check the latest snapshot");
  await source.selectOption("staging");
  assert(await create.isDisabled());
  await source.selectOption("feature/cache");
  await linked.fill("7x");
  assert(await create.isDisabled());
  await linked.fill("#7");
  await sheet.locator("textarea").fill("Keep the **latest**.");
  await button("preview").click();
  await sheet.locator("strong,b").getByText("latest").first().waitFor();
  await snapshot("preview");
  await withConfirmation(()=>page.keyboard.press("Escape"),false);
  assert.equal(await source.inputValue(),"feature/cache");
  await withConfirmation(()=>button("Cancel").click(),true);
  await button("New PR").click();
  assert.equal(await source.inputValue(),"");
  assert.equal(await title.inputValue(),"Check the latest snapshot");
  await source.selectOption("feature/cache");
  assert(await create.isEnabled());
  let release;
  state.pending=new Promise(resolve=>{release=resolve;});
  await create.click();
  await button("Creating…").waitFor();
  assert(await source.isDisabled(),"Source stays locked while the request is pending");
  assert(await page.getByLabel("Target",{exact:true}).isDisabled(),"Target stays locked while the request is pending");
  await outside();
  await page.keyboard.press("Escape");
  assert.equal(await sheet.count(),1,"submission is still pending");
  release();
  delete state.pending;
  await page.locator(".sheet .err").waitFor();
  assert.equal(await linked.inputValue(),"#7");
  assert.equal(await sheet.locator("textarea").inputValue(),"Keep the **latest**.");
  await snapshot("formError",true);
  state.acceptCreation=true;
  await create.click();
  await page.waitForURL(domain+pages.pr);
  await sheet.waitFor({state:"hidden"});
  await button("Merge").waitFor();
  await page.waitForLoadState("networkidle");
  assert.equal(state.writes.length,2);
  for(const {method,path,data} of state.writes){
    assert.equal(method,"POST");
    assert.equal(path,"/api/v1/repos/atlas/prs");
    assert.deepEqual(data,{title:"Check the latest snapshot",body:"Keep the **latest**.",actor:"ui",issue:7,head_branch:"feature/cache",base_branch:"staging"});
  }
  await visit("prs");
  await button("New PR").click();
  assert.equal(await title.inputValue(),"");
  assert.equal(await linked.inputValue(),"");
}
async function checkImages(){
  const loads=[];
  const record=req=>{const p=decodeURIComponent(new URL(req.url()).pathname);if(p.endsWith(".svg")&&p.includes("/blob/"))loads.push(p.split("/blob/")[1]);};
  page.on("request",record);
  await page.goto(domain+"/atlas/blob/feature/cache/docs/guide.md");
  await page.waitForLoadState("networkidle");
  await page.locator(".md img").nth(2).waitFor();
  await page.waitForFunction(()=>document.querySelector(".md").innerText.includes("broken alt"));
  page.off("request",record);
  const shown=await page.locator(".md img").evaluateAll(all=>all.map(i=>({
    data:i.src.startsWith("data:image/svg+xml,"),drawn:i.complete&&i.naturalWidth>0,box:i.getBoundingClientRect().toJSON(),room:i.closest(".md").clientWidth})));
  assert.equal(shown.length,3);
  assert(shown.every(i=>i.data&&i.drawn&&i.box.width<=Math.min(i.room+1,760)),JSON.stringify(shown));
  assert.deepEqual([shown[0].box.width,(await page.locator(".md h1").innerText()).trim()],[48,"Guide"]);
  const text=await page.locator(".md").innerText();
  for(const alt of ["missing alt","photo alt","huge alt","broken alt","outside alt"])assert(text.includes(alt),alt);
  assert.doesNotMatch(text,/<img|!\[|\]\(/);
  assert.equal(await page.locator('.md a[href="https://outside.test/a.svg"]').innerText(),"outside alt");
  assert.equal(await page.locator('.md a[href="https://example.com"] img').count(),1);
  const commit=fixture.prs[0].head_sha;
  assert(loads.includes(commit+"/art/logo.svg")&&loads.includes(commit+"/docs/mark.svg"),loads.join(" "));
  assert.equal(await page.evaluate(()=>window.hacked),undefined);
  state.errors=state.errors.filter(e=>!/^Missing fixture .*missing\.svg$/.test(e));
  await snapshot("images");
  await checkCommentImages(loads,record,commit);
}
async function checkCommentImages(loads,record,commit){
  loads.length=0;
  page.on("request",record);
  state.comments=[{id:102,repo:"atlas",number:14,author:"Kai",body:"See ![pin](docs/mark.svg)",created_at:1,file_path:"src/cache.rs",line:1,side:"new"}];
  await page.goto(domain+pages.files);
  await page.locator(".lcm .md img").waitFor();
  delete state.comments;
  assert.deepEqual(loads,[commit+"/docs/mark.svg"],"An inline comment image must load from the head commit");
  loads.length=0;
  await visit("repos");
  await page.evaluate(()=>{history.pushState(null,"","/atlas/issues/new");dispatchEvent(new PopStateEvent("popstate"));});
  await page.locator(".composer textarea").fill("![draft](docs/mark.svg)");
  await button("preview").click();
  await page.locator(".preview .md img").waitFor();
  await snapshot("commentImages");
  page.off("request",record);
  assert.deepEqual(loads,["staging/docs/mark.svg"],"A new issue preview must use the default branch");
}
const count=pattern=>state.gets.filter(p=>pattern.test(p)).length;
const ticks=(times,every)=>page.evaluate(async([n,ms])=>{
  for(let i=0;i<n;i++){
    window.stream.dispatchEvent(new MessageEvent("update",{data:"tick"}));
    await new Promise(ok=>setTimeout(ok,ms));
  }
},[times,every]);
const until=async(ready,message)=>{
  for(let i=0;i<70&&!ready();i++)await page.waitForTimeout(50);
  assert(ready(),message);
};
const quiet=()=>page.waitForTimeout(1300);
const hang=pattern=>page.evaluate(source=>sessionStorage.setItem("test.hang",source),pattern?.source??"");
async function checkLists(){
  await page.evaluate(()=>localStorage.clear());
  await hang(/health|branches|protection|stats/);
  await page.goto(domain+pages.repos);
  await page.locator("main a.row .rv").first().waitFor();
  assert.doesNotMatch(await main(),/Last known list/);
  state.gets=[];
  await ticks(50,20);
  await quiet();
  const lists=count(/\/repos$/);
  assert(lists>=1&&lists<=4,"50 ticks caused "+lists+" list requests");
  assert.equal(count(/\/events/),lists);
  await hang(/health|repos$|events$|failing$/);
  await page.goto(domain+pages.repos);
  await page.getByText("Last known list",{exact:false}).waitFor();
  assert.match(await main(),/atlas/);
  assert.equal(await page.locator("main .err").count(),0);
  await page.evaluate(()=>localStorage.setItem("anvil.saved",
    localStorage.getItem("anvil.saved").replace("https://forge.test","https://other.test")));
  await page.goto(domain+pages.repos);
  await page.getByText("loading repos",{exact:false}).waitFor();
  assert.doesNotMatch(await main(),/atlas|Last known/);
  await hang();
}
async function checkCode(){
  const loads={code:/\/tree\//,file:/\/blob\//,commits:/\/commits\/.*limit=50/,compare:/\/compare\//,stats:/\/stats/};
  const asked=/\/commits\/.*limit=1&/;
  state.now=Math.floor(Date.now()/1000);
  for(const [name,load] of Object.entries(loads)){
    await visit(name);
    state.gets=[];
    await hang(/health|branches/);
    await page.reload();
    await until(()=>count(load)===1,name+" must load while the support check has no answer");
    await page.locator("main").locator("a.row,table.code,table.st,.bar .m").first().waitFor();
    await quiet();
    await page.evaluate(()=>{window.kept=document.querySelector("main").querySelector("a.row,table.code,table.st,.bar .m");window.scrollTo(0,40);});
    const top=await page.evaluate(()=>window.scrollY);
    state.gets=[];
    await ticks(3,20);
    await until(()=>count(asked)>0,name+" must ask whether its branch moved");
    await quiet();
    assert.equal(count(load),0,name+" reloaded for an unrelated write");
    assert(await page.evaluate(()=>window.kept.isConnected),name+" was drawn again");
    assert.equal(await page.evaluate(()=>window.scrollY),top);
    state.head="f".repeat(40);
    await ticks(1,0);
    await until(()=>count(load)>0,name+" must reload after its branch moved");
    await quiet();
    delete state.head;
    await hang();
  }
  delete state.gets;
  delete state.now;
}
const options=()=>page.locator("select.ref option").allInnerTexts();
const showsBranch=(name,message)=>page.waitForFunction(ref=>document.querySelector("select.ref")?.value===ref,name)
  .catch(()=>assert.fail(message));
async function checkDefaultBranch(){
  const screens={"/atlas/tree":/\/tree\//,"/atlas/commits":/\/commits\/.*limit=50/,"/atlas/stats":/\/stats/};
  state.now=Math.floor(Date.now()/1000);
  for(const [path,load] of Object.entries(screens)){
    delete state.default;
    await visit("repos");
    state.default="main";
    state.gets=[];
    await page.goto(domain+path);
    await showsBranch("main",path+" must leave the saved default branch for the live one");
    if(path!=="/atlas/stats")assert.match(state.gets.find(p=>load.test(p)),/\/staging/,"The saved branch opens first");
    assert.equal(count(/\/repos$/),0,"The default branch must not cost a list of all repos");
    await quiet();
    const loaded=count(load);
    await ticks(1,0);
    await quiet();
    assert.equal(count(load),loaded,path+" reloaded without a change");
    state.default="staging";
    await ticks(1,0);
    await showsBranch("staging",path+" must follow a default branch that changes while it is open");
  }
  delete state.default;
  await page.goto(domain+"/atlas/tree/main");
  await showsBranch("main","A chosen branch must open");
  state.default="staging";
  await ticks(1,0);
  await quiet();
  await showsBranch("main","A chosen branch must stay when the default is another one");
  delete state.default;
  delete state.gets;
  delete state.now;
}
async function checkSlowBranches(){
  const cut=[],asked=/\/branches$/,inFlight=()=>count(asked)-done;
  let done=0;
  const failed=req=>{if(asked.test(req.url()))cut.push(req.url());};
  const finished=req=>{if(asked.test(req.url()))done++;};
  state.now=Math.floor(Date.now()/1000);
  for(const path of ["/atlas/tree","/atlas/commits","/atlas/stats"]){
    delete state.default;
    delete state.pushed;
    delete state.slowBranches;
    await visit("repos");
    state.default="main";
    state.slowBranches=1500;
    state.gets=[];
    cut.length=done=0;
    await page.goto(domain+path);
    page.on("requestfailed",failed);
    page.on("requestfinished",finished);
    await page.waitForFunction(()=>window.stream);
    let writing=true;
    const writes=ticks(20,300).finally(()=>{writing=false;});
    writes.catch(()=>{});
    await page.waitForFunction(()=>document.querySelector("select.ref")?.value==="main",null,{timeout:5500})
      .catch(()=>assert.fail(path+" must show the live default branch while writes keep coming"));
    await page.locator("select.ref option",{hasText:"feature/cache"}).waitFor({state:"attached"});
    assert(writing,path+" showed the live default branch only after the writes stopped");
    state.pushed=["feature/late"];
    await writes;
    await page.locator("select.ref option",{hasText:"feature/late"}).waitFor({state:"attached",timeout:5000});
    assert.deepEqual(cut,[],path+" must let a running branch request finish");
    assert(count(asked)<=7,path+" sent "+count(asked)+" branch requests side by side");
    await until(()=>inFlight()===0,path+" must stop asking once writes stop");
    await ticks(1,0);
    await until(()=>inFlight()===1,path+" must ask again after a write");
    await page.locator(".repo-tabs a").getByText("Issues",{exact:true}).click();
    await until(()=>cut.length===1,path+" must cancel the branch request when it closes");
    page.off("requestfailed",failed);
    page.off("requestfinished",finished);
  }
  for(const key of ["default","pushed","slowBranches","gets","now"])delete state[key];
}
// Refuses the checks of one round together, so no check starts its next round before the others end this one.
const refuseInRounds=size=>{
  const waiting=[];
  return {refused:0,join:()=>new Promise(ok=>{
    waiting.push(ok);
    if(waiting.length===size)for(const go of waiting.splice(0))go();
  })};
};
async function checkOutage(){
  state.now=Math.floor(Date.now()/1000);
  const asked=/\/commits\/.*limit=1&/,tip="/api/v1/repos/atlas/commits/staging";
  for(const [name,load,checks] of [["code",/\/tree\//,2],["compare",/\/compare\//,1]]){
    await visit(name);
    state.gets=[];
    state.rounds=refuseInRounds(checks);
    state.head="e".repeat(40);
    state.fail.add(tip);
    await ticks(1,0);
    await until(()=>state.rounds.refused===2*checks,name+" must repeat every failed branch check");
    assert.equal(count(load),0,name+" loaded without knowing that its branch moved");
    state.fail.clear();
    delete state.rounds;
    await until(()=>count(load)>0,name+" must find the push once the server recovers, without another write");
    await quiet();
    const answered=count(asked);
    await page.waitForTimeout(2500);
    assert.equal(count(asked),answered,name+" must stop asking after an answer");
    delete state.head;
  }
  await visit("stats");
  state.gets=[];
  const checks="/api/v1/repos/atlas/checks/"+fixture.prs[0].head_sha;
  state.fail.add(checks);
  await ticks(1,0);
  await until(()=>count(/\/checks\//)>=2,"stats must ask again after a failed check request");
  assert.equal(count(/\/stats/),0,"stats loaded without knowing that its checks changed");
  state.checks=[{name:"queued",state:"pending",summary:"Awaiting runner"}];
  state.fail.clear();
  await until(()=>count(/\/stats/)>0,"stats must find the changed checks once the server recovers");
  delete state.checks;
  await visit("code");
  state.gets=[];
  state.pushed=["feature/new"];
  await ticks(1,0);
  await page.locator("select.ref option",{hasText:"feature/new"}).waitFor({state:"attached"});
  state.fail.add("/api/v1/repos/atlas/branches");
  await ticks(1,0);
  await quiet();
  assert((await options()).includes("feature/new"),"A failed branch list must keep the known branches");
  assert.equal(count(/\/tree\//),0,"A new branch must not reload the code");
  state.fail.clear();
  delete state.pushed;
  delete state.gets;
  delete state.now;
}
try{
  const selected=process.env.VIEWS?.split(",")||Object.keys(pages);
  for(const name of selected){
    await visit(name);
    if(name==="stats"){
      assert.match(await main(),/Rust/,"The Stats tab must resolve the default branch");
      assert.match(await main(),/src\/cache\.rs/,"The Stats report must render its file data");
    }
  }
  assert.deepEqual(state.writes,[]);
  if(!process.env.VIEWS || process.env.TEST_SHEETS) {
    await checkLook({page,visit,settle,mobile,state,running:fixture.prs[0].head_sha});
    await checkNeedsLook({page,visit,snapshot,button,ticks,until,state,width});
    await checkLateSupport({page,url:name=>domain+pages[name],button,state});
    await checkImages();
    await checkSheets();
    await checkMergeHead();
    await checkMotion();
    await checkBackGuard();
    await checkFragmentBackGuard();
    await checkLabelCount();
    await checkNewPR();
    await checkLists();
    await checkCode();
    await checkDefaultBranch();
    await checkSlowBranches();
    await checkOutage();
  }
  assert.deepEqual(state.errors,[]);
  console.log("ok",engine,width,colorScheme,selected.length,"routes",state.writes.length?"plus sheets, checks and mock writes":"");
}finally{await browser.close();}
