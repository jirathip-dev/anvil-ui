// State labels and the floating tab bar in the committed WASM. Driven by browser.mjs.
import assert from "node:assert/strict";

const LISTS=["repos","activity","prs","allprs","issues","pr","commits","checks"];
const top=(page,selector)=>page.locator(selector).last().evaluate(el=>el.getBoundingClientRect().top);

async function checkLabels(page,visit){
  for(const name of LISTS){
    await visit(name);
    const unnamed=await page.locator("main .state").evaluateAll(nodes=>nodes
      .filter(n=>!n.getAttribute("aria-label")||n.title!==n.getAttribute("aria-label")||!n.querySelector("svg"))
      .map(n=>n.outerHTML.slice(0,120)));
    assert.deepEqual(unnamed,[],name+" has a state icon without a label and tooltip");
  }
  await visit("prs");
  assert(await page.locator("main .work .slot .state").count()>0,"PR rows show their state as an icon");
  assert.equal(await page.locator("main .state.go").count(),1,"Only the running check moves");
  assert.equal(await page.locator("main .st-need, main .card.need").count(),0,"Amber only asks for the user");
}

// Runs in the page: the lowest contrast of the text and icons in each node, as drawn over every layer below them.
function drawnContrast(nodes){
  const pen=Object.assign(document.createElement("canvas"),{width:1,height:1}).getContext("2d",{willReadFrequently:true});
  const read=color=>{
    pen.clearRect(0,0,1,1);pen.fillStyle=color;pen.fillRect(0,0,1,1);
    const [r,g,b,a]=pen.getImageData(0,0,1,1).data;
    return [r,g,b,a/255];
  };
  const over=(top,under)=>top.slice(0,3).map((v,i)=>v*top[3]+under[i]*(1-top[3]));
  const light=rgb=>rgb.map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4).reduce((sum,v,i)=>sum+v*[.2126,.7152,.0722][i],0);
  const layers=el=>{
    const {backgroundColor,backgroundImage}=getComputedStyle(el);
    const gradients=backgroundImage.match(/gradient\((?:[^()]|\([^()]*\))*\)/g)??[];
    return [[backgroundColor],...gradients.reverse().map(g=>g.match(/[a-z]+\([^()]*\)/g)??[])].filter(stops=>stops.length);
  };
  const inks=node=>[node,...node.querySelectorAll("*")].filter(el=>el.matches("svg")||[...el.childNodes].some(n=>n.nodeType===3&&n.data.trim()));
  return nodes.map(node=>Math.min(...inks(node).map(el=>{
    const chain=[];
    for(let up=el;up;up=up.parentElement)chain.unshift(up);
    const shown=chain.reduce((all,up)=>all*Number(getComputedStyle(up).opacity),1);
    if(!shown)return Infinity;
    const grounds=chain.flatMap(layers).reduce((under,stops)=>stops.flatMap(stop=>under.map(base=>over(read(stop),base))),[[255,255,255]]);
    const ink=read(getComputedStyle(el).color);
    ink[3]*=shown;
    return Math.min(...grounds.map(ground=>{
      const [a,b]=[light(over(ink,ground)),light(ground)];
      return (Math.max(a,b)+.05)/(Math.min(a,b)+.05);
    }));
  })));
}

async function checkLineNumbers(page,visit){
  for(const name of ["files","file"]){
    await visit(name);
    const ratios=(await page.locator("main td.ln").evaluateAll(drawnContrast)).filter(Number.isFinite);
    const worst=ratios.length?Math.min(...ratios):0;
    if(process.env.DEBUG_UI)console.log(name,"line numbers",worst.toFixed(2));
    assert(worst>=4.5,name+" line numbers have contrast "+worst.toFixed(2));
  }
}

// Holds the pointer down on one control of each kind. A phone context has no hover, so it draws the touch colours.
async function checkPressed(page,visit,mobile){
  const kinds=new Set();
  const press=async(where,scope)=>{
    const found=page.locator(scope+" :is(button:enabled,.btn):visible");
    const names=await found.evaluateAll(all=>all.map(el=>el.tagName+"."+[...el.classList].sort().join(".")));
    for(const [i,kind] of names.entries()){
      if(kinds.has(kind))continue;
      kinds.add(kind);
      const control=found.nth(i);
      await control.hover();
      await page.mouse.down();
      const [pressed,[ratio]]=[await control.evaluate(el=>el.matches(":active")),await control.evaluateAll(drawnContrast)];
      await page.mouse.up();
      if(process.env.DEBUG_UI)console.log(where,kind,"pressed",ratio.toFixed(2));
      assert(pressed,where+" "+kind+" was not pressed");
      assert(ratio>=4.5,where+" "+kind+" has contrast "+ratio.toFixed(2)+" while pressed");
    }
  };
  const hold=()=>page.evaluate(()=>addEventListener("click",event=>{event.preventDefault();event.stopImmediatePropagation();},true));
  for(const name of ["pr","files","file","prs","issues","issue","new","commit","commits","branches","compare"]){
    await visit(name);
    assert.equal(await page.evaluate(()=>matchMedia("(hover:hover)").matches),!mobile,"Pressed colours need the right pointer");
    await hold();
    await press(name,"body");
  }
  for(const kind of ["BUTTON.","BUTTON.tool","BUTTON.primary","A.btn","A.btn.on","A.btn.primary"])
    assert(kinds.has(kind),"No "+kind+" was pressed");
}

async function checkClosedRest(page,visit,state,running){
  state.closedHead=running;
  await visit("allprs");
  assert.equal(await page.locator("main .state-end .state.st-check").count(),4,"Closed PRs on a running commit still show its checks");
  assert.equal(await page.locator("main .state.go").count(),1,"Checks of a closed or merged PR must not move");
  delete state.closedHead;
}

async function checkTabBar(page,visit,settle){
  const view=page.viewportSize();
  await page.setViewportSize({width:view.width,height:430});
  const bar=page.locator("nav.global");
  const small=()=>page.evaluate(()=>document.documentElement.hasAttribute("data-small"));
  const height=()=>bar.evaluate(el=>el.getBoundingClientRect().height);
  const scroll=async y=>{
    await page.evaluate(to=>scrollTo(0,to),y);
    await settle();
    await page.waitForTimeout(350);
  };
  for(const name of ["activity","repos","allprs","commits"]){
    await visit(name);
    const max=await page.evaluate(()=>document.documentElement.scrollHeight-innerHeight);
    assert(max>0,name+" must scroll at this height");
    const full=await height();
    await scroll(max);
    for(const forced of [false,true]){
      if(forced)await page.evaluate(()=>document.documentElement.removeAttribute("data-small"));
      if(forced)await page.waitForTimeout(350);
      const last=await page.locator("main a.row, main .row").last().evaluate(el=>el.getBoundingClientRect().bottom);
      assert(last<=await top(page,"nav.global"),name+" hides its last row behind the tab bar");
    }
    await scroll(0);
    assert.equal(await small(),false,name+" must start with the full tab bar");
    if(max<80)continue;
    await scroll(max/2);
    assert.equal(await small(),true,name+" must shrink the tab bar on the way down");
    assert(await height()<full,name+" tab bar did not get smaller");
    await scroll(max/2-40);
    assert.equal(await small(),false,name+" must bring the tab bar back on the way up");
  }
  await page.setViewportSize(view);
}

export async function checkLook({page,visit,settle,mobile,state,running}){
  await checkLabels(page,visit);
  await checkLineNumbers(page,visit);
  await checkPressed(page,visit,mobile);
  await checkClosedRest(page,visit,state,running);
  if(mobile)await checkTabBar(page,visit,settle);
}
