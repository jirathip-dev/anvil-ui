// "Needs a look" on Repos in the committed WASM. Driven by browser.mjs.
import assert from "node:assert/strict";

const FAILING="/api/v1/prs/failing";

export async function checkNeedsLook({page,visit,snapshot,button,ticks,until,state,width}){
  const look=page.locator("main .look"),rows=look.locator("a.row");
  const asked=()=>state.gets.filter(p=>p===FAILING).length;

  state.failing=0;
  await visit("repos","look-none");
  assert.equal(await look.count(),0,"Nothing to look at must not leave an empty box");
  assert.equal(await page.locator("main .err").count(),0);

  for(const [failing,shown,summary] of [[1,1,"1 failed check"],[5,5,"5 failed checks"],[12,5,"12 failed checks"]]){
    state.failing=failing;
    await visit("repos","look-"+failing);
    assert.equal(await look.locator("h2").innerText(),"Needs a look");
    assert.equal(await look.locator("p").innerText(),summary);
    assert.equal(await rows.count(),shown);
    assert.equal(await button("Show all").count(),failing>shown?1:0);
    assert((await look.boundingBox()).y<(await page.locator("main .filter").boundingBox()).y,"Repos must start with the headline");
    const cut=await look.locator("b").evaluateAll(all=>all.filter(b=>[b,...b.children].some(el=>el.scrollWidth>el.clientWidth+1)).map(b=>b.textContent));
    assert.deepEqual(cut,[],"A row must show its repository and number at "+width);
  }
  await button("Show all").click();
  assert.equal(await rows.count(),12);
  assert.equal(await button("Show all").count(),0);
  await snapshot("look-all");

  const view=page.viewportSize();
  await page.setViewportSize({...view,width:320});
  state.failing=2;
  state.failingRepo="mobile-build-infrastructure";
  await visit("repos","look-long");
  const names=await look.locator("b").evaluateAll(all=>all.map(b=>{
    const [repo,number]=b.children,box=b.getBoundingClientRect(),end=number.getBoundingClientRect();
    return {text:b.textContent,cut:repo.scrollWidth>repo.clientWidth,
      whole:end.width>0&&end.right<=box.right+.5&&number.scrollWidth<=number.clientWidth+1};
  }));
  assert.deepEqual(names,[13,14].map(n=>({text:state.failingRepo+"#"+n,cut:true,whole:true})),"A long repository name must not hide the number");
  delete state.failingRepo;
  await page.setViewportSize(view);
  await visit("repos","look-back");

  state.failing=1;
  state.gets=[];
  await ticks(1,0);
  await until(()=>asked()>0,"A write must refresh the failing pull requests");
  await page.waitForFunction(()=>document.querySelectorAll("main .look a.row").length===1);
  await page.keyboard.press("j");
  assert(await rows.first().evaluate(row=>row===document.activeElement),"j must start at the first failing pull request");

  state.fail.add(FAILING);
  await ticks(1,0);
  await page.locator("main .err").getByText("Failed checks could not be loaded",{exact:false}).waitFor();
  assert.equal(await rows.count(),1,"A failed refresh must keep the last known rows");
  await visit("repos","look-failed",true);
  assert.equal(await look.count(),0);
  assert.match(await page.locator("main .err").innerText(),/^Failed checks could not be loaded/);
  state.fail.clear();
  await ticks(1,0);
  await rows.first().waitFor();
  assert.equal(await page.locator("main .err").count(),0);
  await rows.first().click();
  await page.waitForURL("**/atlas/pulls/13");

  const forget=()=>page.evaluate(()=>localStorage.clear());
  for(const saved of [false,true]){
    const requests=[];
    for(const extra of [0,60]){
      state.moreRepos=extra;
      await visit("repos","look-start");
      if(!saved)await forget();
      state.gets=[];
      await visit("repos","look-repos-"+extra+(saved?"-saved":"-first"));
      requests.push(state.gets.map(p=>p.split("?")[0]).sort());
    }
    assert.deepEqual(requests[1],requests[0],"Requests must not grow with the number of repositories");
    for(const once of [FAILING,"/api/v1/repos"])
      assert.equal(requests[0].filter(p=>p===once).length,1,once+" must be asked for once, saved: "+saved);
  }

  await forget();
  let answer;
  state.health=new Promise(ok=>{answer=ok;});
  state.failing=12;
  state.gets=[];
  await page.goto(page.url());
  await button("Show all").click();
  assert.equal(await rows.count(),12);
  const search=page.locator("nav.global a",{hasText:"Search"});
  assert.equal(await search.count(),0,"The server must not have said yet what it supports");
  answer();
  await search.waitFor({state:"attached"});
  await page.waitForLoadState("networkidle");
  assert.equal(await rows.count(),12,"Learning what the server supports must keep all rows open");
  assert.equal(asked(),1,"Learning what the server supports must not ask again");
  delete state.health;

  await page.evaluate(()=>sessionStorage.setItem("test.refuse","1"));
  state.fail.add(FAILING);
  await visit("repos","look-refused",true);
  assert.equal(await rows.count(),0);
  state.fail.clear();
  await page.evaluate(()=>{sessionStorage.removeItem("test.refuse");window.stream.connect();});
  await page.waitForFunction(()=>document.querySelectorAll("main .look a.row").length===5);
  assert.equal(await page.locator("main .err").count(),0,"The page must recover with the stream, without another event");
  for(const key of ["failing","moreRepos","gets"])delete state[key];
}
