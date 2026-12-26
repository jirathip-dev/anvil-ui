// Issue pages in the committed WASM while the server has not said yet what it supports. Driven by browser.mjs.
import assert from "node:assert/strict";

const SHA="abc1234567890",HREF="/atlas/commit/"+SHA;

export async function checkLateSupport({page,url,button,state}){
  const link=page.locator(`main a[href="${HREF}"]`),search=page.locator("nav.global a",{hasText:"Search"});
  const open=async name=>{
    let answer;
    await page.goto(url("repos"));
    await page.waitForLoadState("networkidle");
    await page.evaluate(()=>localStorage.clear());
    state.health=new Promise(ok=>{answer=ok;});
    state.gets=[];
    await page.goto(url(name));
    await page.locator("main textarea").waitFor();
    return async()=>{
      assert.equal(await search.count(),0,"The server must not have said yet what it supports");
      assert.equal(await link.count(),0,"A commit must not be a link before the server is known to support it");
      const asked=state.gets.length;
      answer();
      await search.waitFor({state:"attached"});
      await page.waitForLoadState("networkidle");
      return state.gets.slice(asked);
    };
  };
  state.issueBody="Broken since "+SHA+".";
  state.comments=[{id:101,repo:"atlas",number:7,author:"Kai",body:"Same in "+SHA+".",created_at:1}];

  let learn=await open("issue");
  const draft=page.locator("main textarea");
  await page.locator("main .md",{hasText:SHA}).nth(1).waitFor();
  await draft.fill("Fixed");
  await draft.evaluate(area=>{window.draft=area;});
  const again=await learn();
  assert.equal(await link.count(),2,"The description and the comment must link the commit once the server supports it");
  assert(await draft.evaluate(area=>area===window.draft&&area===document.activeElement&&area.value==="Fixed"),"A comment being written must stay in place");
  assert.deepEqual(again.filter(p=>p.includes("/issues/")),[],"Learning what the server supports must not load the issue again");
  await draft.fill("");

  learn=await open("new");
  await page.locator("main textarea").fill("Broken since "+SHA+".");
  await button("preview").click();
  await page.locator("main .preview .md",{hasText:SHA}).waitFor();
  await learn();
  assert.equal(await link.count(),1,"An open preview must link the commit once the server supports it");
  await button("write").click();
  await page.locator("main textarea").fill("");
  for(const key of ["health","issueBody","comments","gets"])delete state[key];
}
