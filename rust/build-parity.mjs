import {readFileSync,writeFileSync,mkdirSync,existsSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {dirname,resolve} from "node:path";
import {spawnSync} from "node:child_process";
const dir=dirname(fileURLToPath(import.meta.url));
const root=resolve(dir,".."),dist=resolve(dir,"dist"),pkg=resolve(dist,"pkg");
if(!existsSync(resolve(pkg,"graintracer_rust_bg.wasm")))throw Error("Build WASM first: wasm-pack build --target web --release --out-dir dist/pkg --out-name graintracer_rust");
const legacy=readFileSync(resolve(root,"index.html"),"utf8");
let html=legacy;
function replaceUnique(from,to){
 if(html.split(from).length!==2)throw Error("Missing or ambiguous legacy marker: "+from.slice(0,80));
 html=html.replace(from,()=>to);
}
function replaceRange(start,end,body){
 const i=html.indexOf(start),j=html.indexOf(end,i+start.length);
 if(i<0||j<0||html.indexOf(start,i+1)>=0)throw Error("Missing or ambiguous legacy range: "+start);
 html=html.slice(0,i)+body+"\n"+html.slice(j);
}
const marker="<script>\n(()=>{\n'use strict';";
replaceUnique(marker,`<script type="module">
import init, * as rust from "./pkg/graintracer_rust.js";
await init();
window.grainTracerRustEngine=true;
const rustError=e=>e instanceof Error?e:new Error(String(e));
(()=>{\n'use strict';`);
replaceRange("function strokeInterval(","\nfunction physicalUnitFactor(",`function measureIntersections(strokes,width,height,tolerance=0){
 try{return JSON.parse(rust.measure_intersections(JSON.stringify(strokes),width,height,tolerance))}
 catch(e){throw rustError(e)}
}`);
replaceRange("function adjustPixels(","return {QUALITY_DEFAULTS",`function adjustPixels(data,w,h,settings){
 const q=normalizeQuality(settings);
 try{rust.adjust_pixels(data,w,h,q.brightness,q.contrast,q.saturation,q.sharpness);return data}
 catch(e){throw rustError(e)}
}
function recommendColors(data){
 try{return JSON.parse(rust.recommend_colors(data))}
 catch(e){throw rustError(e)}
}`);
replaceRange("function planComponents(","function newPlan(",`function runRustPlan(strokes,w,h,onProgress){
 return new Promise((resolve,reject)=>{
   let worker;
   try{worker=new Worker(new URL("./plan-worker.js",import.meta.url),{type:"module"})}
   catch(e){reject(e);return}
   const finish=(error,marks)=>{worker.terminate();error?reject(new Error(error)):resolve(marks)};
   worker.onerror=e=>finish(e.message||"求積法Worker起動失敗");
   worker.onmessageerror=()=>finish("求積法Worker通信失敗");
   worker.onmessage=e=>{if(e.data.error)finish(e.data.error);else if(e.data.marks){onProgress(1);finish(null,e.data.marks)}};
   onProgress(0);try{worker.postMessage({strokes,w,h})}catch(e){finish(String(e))}
 })
}`);
replaceUnique('const marks=planComponents(trace,src.width,src.height,n=>status("求積法 原画像走査 "+Math.round(n*100)+"%"));','const marks=await runRustPlan(trace,src.width,src.height,n=>status("求積法 原画像走査 "+Math.round(n*100)+"%"));');
replaceRange("function segmentDistance(","function updateStrokeEditControls(",`function segmentDistance(p,a,b){return rust.segment_distance(p.x,p.y,a.x,a.y,b.x,b.y)}`);
replaceRange("async function parseBmpHeader(","function computePreviewSize(",`async function parseBmpHeader(file){
 if(!(file instanceof Blob))throw new BmpError("BMPファイルを読み込めません。");
 try{return JSON.parse(rust.parse_bmp_header(new Uint8Array(await file.slice(0,Math.min(file.size,256)).arrayBuffer()),file.size))}
 catch(e){throw new BmpError(String(e?.message||e))}
}`);
replaceRange("  const xMap = new Uint32Array(target.width);","  // Only rows represented", "");
replaceRange("    let out = ty * target.width * 4;","    if (ty % 20",`    rust.sample_image_row(row,rgba.subarray(ty*target.width*4,(ty+1)*target.width*4),header.width,header.bytesPerPixel,0);`);
replaceRange("    for(let tx=0;tx<target.width;tx++){","    if(ty%32",`    rust.sample_image_row(row,rgba.subarray(ty*target.width*4,(ty+1)*target.width*4),w,header.bytesPerPixel,0);`);
replaceRange("  for(let i=0;i<p.width;i++){","  if(j%32",`  const begin=(sy-cacheStart)*h.rowBytes+x*h.channels;
  rust.sample_image_row(cache.subarray(begin,begin+w*h.channels),out.data.subarray(j*p.width*4,(j+1)*p.width*4),w,h.channels,h.channels===3?1:h.photo===0?3:2);`);
replaceRange("function csvText(","function resultStem(",`function csvText(rows){
 return rust.csv_text(JSON.stringify(rows.map(r=>r.map(v=>String(v??"")))))
}`);
replaceRange("function planMetrics(","function runRustPlan(",`function planMetrics(width,height,marks,cal){
 const inside=marks.filter(m=>m.kind==="inside").length,edge=marks.filter(m=>m.kind==="edge").length;
 return JSON.parse(rust.plan_metrics(width,height,inside,edge,cal?.x??1,cal?.y??1,!!cal))
}`);
replaceRange("async function digestHex(","async function fingerprintSource(",`async function digestHex(parts){
 return rust.sha256_parts(...parts.map(p=>new Uint8Array(p)))
}`);
if(html.slice(0,html.indexOf('<script type="module">'))!==legacy.slice(0,legacy.indexOf(marker)))throw Error("Unexpected UI/template modification");
mkdirSync(dist,{recursive:true});
writeFileSync(resolve(dist,"index.html"),html);
writeFileSync(resolve(dist,"plan-worker.js"),`import init,{plan_components} from "./pkg/graintracer_rust.js";
self.onmessage=async e=>{try{await init();const {strokes,w,h}=e.data;self.postMessage({marks:JSON.parse(plan_components(JSON.stringify(strokes),w,h))})}catch(err){self.postMessage({error:err?.message||String(err)})}};
`);
const pj=resolve(pkg,"package.json");
if(existsSync(pj)){const p=JSON.parse(readFileSync(pj,"utf8"));p.type="module";writeFileSync(pj,JSON.stringify(p,null,2));}
const start=html.indexOf('<script type="module">')+'<script type="module">'.length;
const js=html.slice(start,html.indexOf("</script>",start));
const check=spawnSync(process.execPath,["--input-type=module","--check"],{input:js,encoding:"utf8"});
if(check.status!==0)throw Error(check.stderr);
console.log("Built parity UI: original HTML/CSS preserved; Rust measurement, image adjustment and line search active.");
