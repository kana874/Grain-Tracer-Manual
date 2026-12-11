import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
import init,* as rust from "./dist/pkg/graintracer_rust.js";
await init({module_or_path:readFileSync(new URL("./dist/pkg/graintracer_rust_bg.wasm",import.meta.url))});
const app=readFileSync(new URL("../src/app.js",import.meta.url),"utf8");
const cut=(s,a,b)=>s.slice(s.indexOf(a),s.indexOf(b,s.indexOf(a)+a.length));
const legacy=Function(cut(app,"function strokeInterval(","function physicalUnitFactor(")+cut(app,"function planComponents(","function newPlan(")+"\nreturn {measureIntersections,planComponents}")();
const im=readFileSync(new URL("../src/imaging.js",import.meta.url),"utf8").replace(/^export .*$/gm,"");
const img=Function(im+"\nreturn {adjustPixels,recommendColors}")();
const s=(points,width=2)=>({points:points.map(([x,y])=>({x,y})),width,color:"#ff3030",opacity:1});
const square=s([[20,20],[80,20],[80,80],[20,80],[20,20]]);
let seed=20261209;
const rand=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/4294967296);
const fixtures=[[],[square],[s([[50,0],[50,100]]),s([[50,0],[50,100]])],[s([[0,0],[0,100]]),s([[0,25],[100,25]])],[s([[0,0],[100,100]]),s([[100,0],[0,100]])]];
for(let i=0;i<20;i++)fixtures.push(Array.from({length:12},()=>s(Array.from({length:4},()=>[rand()*100,rand()*100]),1+rand()*8)));
function approx(a,b){
 if(typeof a==="number"){assert.ok(Math.abs(a-b)<=1e-8*Math.max(1,Math.abs(a)),`${a} != ${b}`)}
 else if(Array.isArray(a)){assert.equal(a.length,b.length);a.forEach((v,i)=>approx(v,b[i]));}
 else if(a&&typeof a==="object"){assert.deepEqual(Object.keys(a).sort(),Object.keys(b).sort());for(const k of Object.keys(a))approx(a[k],b[k]);}
 else assert.equal(a,b);
}
for(const strokes of fixtures){
 for(const gap of [0,3,10])approx(legacy.measureIntersections(strokes,100,100,gap),JSON.parse(rust.measure_intersections(JSON.stringify(strokes),100,100,gap)));
 approx(legacy.planComponents(strokes,100,100),JSON.parse(rust.plan_components(JSON.stringify(strokes),100,100)));
}
for(const settings of [{brightness:0,contrast:0,saturation:0,sharpness:0},{brightness:10,contrast:25,saturation:-30,sharpness:75},{brightness:-50,contrast:-50,saturation:100,sharpness:100}]){
 const a=Uint8ClampedArray.from({length:64*48*4},(_,i)=>i%4===3?255:Math.floor(rand()*256)),b=a.slice();
 img.adjustPixels(a,64,48,settings);
 rust.adjust_pixels(b,64,48,settings.brightness,settings.contrast,settings.saturation,settings.sharpness);
 assert.deepEqual(a,b);
 approx(img.recommendColors(a),JSON.parse(rust.recommend_colors(b)));
}
console.log("Legacy parity: "+fixtures.length+" trace fixtures, 3 tolerances, planimetry, 3 image adjustment fixtures passed.");

const reportLegacy=Function(cut(app,"function macroMArea(","function resultStem(")+cut(app,"function planMetrics(","function planComponents(")+"\nreturn {csvText,planMetrics}")();
const rows=[["測定線","平均粒径 [µm]"],["H1",1.25],["quote \" test",null]];
assert.equal(rust.csv_text(JSON.stringify(rows.map(r=>r.map(v=>String(v??""))))),reportLegacy.csvText(rows));
for(const cal of [null,{x:0.5,y:0.75}]){
 const marks=[{kind:"inside"},{kind:"inside"},{kind:"edge"}];
 approx(reportLegacy.planMetrics(100,120,marks,cal),JSON.parse(rust.plan_metrics(100,120,2,1,cal?.x??1,cal?.y??1,!!cal)));
}
const {createHash}=await import("node:crypto");
const parts=[Buffer.from("123|100|120|24"),Buffer.from([1,2,3]),Buffer.from([4,5]),Buffer.from([6])];
assert.equal(rust.sha256_parts(...parts),createHash("sha256").update(Buffer.concat(parts)).digest("hex"));
console.log("Report metrics, CSV and source fingerprint parity passed.");

const r=JSON.parse(rust.measure_intersections(JSON.stringify([square]),100,100,0));
const report=JSON.parse(rust.intercept_report(JSON.stringify(r),JSON.stringify([null,null,null,null,null,null]),JSON.stringify({x:.5,y:.5}),"手動入力",0,100,100));
assert.equal(report.length,10);assert.equal(report[0].length,17);
const plan=JSON.parse(rust.plan_report(100,100,2,2,JSON.stringify({x:.5,y:.5}),"手動入力","auto",true,100,100));
assert.equal(plan[0].length,20);assert.equal(plan[1][2],"3");
const pr=[];approx(JSON.parse(rust.plan_components_with_progress(JSON.stringify([square]),100,100,n=>pr.push(n))),JSON.parse(rust.plan_components(JSON.stringify([square]),100,100)));assert.equal(pr[0],0);assert.equal(pr.at(-1),1);
const svg=new TextDecoder().decode(rust.boundary_svg(JSON.stringify([square]),100,100));assert.ok(svg.includes('stroke-linejoin="round"'));
const png=rust.boundary_png(new Uint8Array(100*100*4),100,100,JSON.stringify([square]),100,100);assert.deepEqual(Array.from(png.slice(0,8)),[137,80,78,71,13,10,26,10]);
const project={format:"graintracer-manual",formatVersion:1,source:{fingerprint:"abc",width:100,height:100},strokes:[square]};
approx(JSON.parse(rust.workspace_validate(JSON.stringify(project),"abc",100,100)),[square]);
assert.throws(()=>rust.workspace_validate(JSON.stringify(project),"wrong",100,100));
console.log("Native shared report, plan progress, SVG/PNG and workspace validation passed.");
