// Regenerate the Light and Dark projections without touching migration palettes.
import { readFileSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";

export const design = JSON.parse(readFileSync("design/ui.json","utf8"));
const write = process.argv.includes("--write");
const read = path => readFileSync(path,"utf8");
function update(path, after) {
  if (write) writeFileSync(path, after);
  else assert(read(path)===after,path+" drifted from design/ui.json. Run node scripts/design.mjs --write");
}
const common = {bg:"background",card:"surface",edge:"edge",line:"line",fg:"text",mute:"muted",link:"reference"};
const code = {kw:"codeKeyword",ty:"codeType",st:"codeString",nu:"codeNumber",mc:"codeMacro"};
const web = {...common,...code,l:"text",g:"success",a:"warning",r:"error",p:"role",c:"technical",open:"building",check:"checking","lift-a":"raisedTop","lift-b":"raisedBottom",
  "add-bg":"addLine","add-em":"addMark","del-bg":"delLine","del-em":"delMark",hl:"hitMark"};
const rust = {...common,accent:"text",ok:"success",needs_you:"warning",bad:"error",merged:"role",info:"technical",open:"building",checking:"checking",raised_top:"raisedTop",raised_bottom:"raisedBottom",
  add_bg:"addLine",add_em_bg:"addMark",del_bg:"delLine",del_em_bg:"delMark",hl_bg:"hitMark",syn_keyword:"codeKeyword",syn_type:"codeType",syn_string:"codeString",syn_number:"codeNumber",syn_macro:"codeMacro"};
const apple = {...common,accent:"text",green:"success",needsYou:"warning",red:"error",purple:"role",cyan:"technical",open:"building",checking:"checking",raisedTop:"raisedTop",raisedBottom:"raisedBottom",
  addBackground:"addLine",addEmphasis:"addMark",delBackground:"delLine",delEmphasis:"delMark",hit:"hitMark",codeKeyword:"codeKeyword",codeType:"codeType",codeString:"codeString",codeNumber:"codeNumber",codeMacro:"codeMacro"};
const path = "dist/@/schemes/clean.json";
const clean = JSON.parse(read(path));
const cssPath = "dist/@/app.css";
let css = read(cssPath);
for (const mode of ["light","dark"]) {
  const tokens = clean.schemes[mode].tokens;
  for (const [key,role] of Object.entries(web)) {
    assert.match(design[mode][role],/^[0-9a-f]{6}$/);
    tokens["--"+key] = "#"+design[mode][role];
    if ("--fk-"+key in tokens) tokens["--fk-"+key]=tokens["--"+key];
  }
  const root = new RegExp(":root\\{color-scheme:"+mode+";[^}]*\\}");
  assert(root.test(css));
  css=css.replace(root,":root{color-scheme:"+mode+";"+Object.entries(tokens)
    .filter(([key])=>!key.startsWith("--fk-")).map(([k,v])=>k+":"+v).join(";")+"}");
}
const dims = {"--s2":design.space.inline+"px","--s3":design.space.row+"px","--s4":design.space.sheet+"px","--cycle":design.activity.cycleMs+"ms"};
for(const [key,value] of Object.entries(dims)){
  const pat=new RegExp(key+":[^;]+;");
  assert(pat.test(css),key);
  css=css.replace(pat,key+":"+value+";");
}
update(cssPath,css);
update(path,JSON.stringify(clean,null,2)+"\n");
function native(file,section,roles,swift) {
  const seen = new Set();
  const after=read(file).replace(section,(block,name)=>{
    const mode=name.toLowerCase();
    seen.add(mode);
    for(const [key,role] of Object.entries(roles)){
      const expr=new RegExp("(\\b"+key+": (?:RgbaColor::rgb\\(|Color\\(hex: )0x)[\\da-fA-F_]+\\)");
      assert(expr.test(block),file+" missing "+mode+" "+key);
      const hex = design[mode][role];
      block=block.replace(expr,(_,prefix)=>prefix+(swift?hex.toUpperCase():("00"+hex).match(/..../g).join("_"))+")");
    }
    return block;
  });
  assert.equal(seen.size,2);
  update(file,after);
}
native("crates/anvil-client/src/theme.rs",/pub const fn clean_(light|dark)\(\)[\s\S]*?\n    \}/g,rust,false);
native("apple/AnvilUI/Sources/AnvilUI/Theme/AnvilScheme.swift",/static let clean(Light|Dark) = AnvilPalette\([\s\S]*?\n +\)/g,apple,true);
// The first frame of an installed app: the web start screen, the browser bar and the iPhone launch screen.
const page = "#"+design.dark.background;
const first = (file,pattern) => update(file,read(file).replace(pattern,(_,before)=>before+page));
first("dist/@/manifest.webmanifest",/("(?:background|theme)_color": ")#[\da-f]+/g);
first("dist/index.html",/(<meta name="theme-color" content=")#[\da-f]+/);
const launchPath = "apple/AnvilApp/Resources/Assets.xcassets/LaunchBackground.colorset/Contents.json";
const launch = JSON.parse(read(launchPath));
assert.equal(launch.colors.length,2);
for (const {appearances,color} of launch.colors) {
  const channels = design[appearances?.[0].value ?? "light"].background.match(/../g).map(v=>(parseInt(v,16)/255).toFixed(3));
  ["red","green","blue"].forEach((name,i)=>{ color.components[name]=channels[i]; });
}
update(launchPath,JSON.stringify(launch,null,2).replace(/^( *"[\w-]+"): /gm,"$1 : ")+"\n");
