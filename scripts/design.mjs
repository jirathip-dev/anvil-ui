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
const web = {...common,l:"text",g:"success",a:"warning",r:"error",p:"role",c:"model"};
const rust = {...common,accent:"text",ok:"success",warn:"warning",bad:"error",merged:"role",info:"model"};
const apple = {...common,accent:"text",green:"success",amber:"warning",red:"error",purple:"role",cyan:"model"};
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
      block=block.replace(expr,(_,prefix)=>prefix+(swift?hex.toUpperCase():hex.match(/../g).join("_"))+")");
    }
    return block;
  });
  assert.equal(seen.size,2);
  update(file,after);
}
native("crates/anvil-client/src/theme.rs",/pub const fn clean_(light|dark)\(\)[\s\S]*?\}\)/g,rust,false);
native("apple/AnvilUI/Sources/AnvilUI/Theme/AnvilScheme.swift",/static let clean(Light|Dark) = AnvilPalette\([\s\S]*?\n +\)/g,apple,true);
