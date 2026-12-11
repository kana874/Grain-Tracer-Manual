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
replaceRange("function planComponents(","function newPlan(",`let activePlanWorker=null;
function runRustPlan(strokes,w,h,onProgress){
 return new Promise((resolve,reject)=>{
   let worker;
   try{worker=new Worker(new URL("./plan-worker.js",import.meta.url),{type:"module"})}
   catch(e){reject(e);return}
   const finish=(error,marks)=>{worker.terminate();if(activePlanWorker?.worker===worker)activePlanWorker=null;error?reject(new Error(error)):resolve(marks)};
   activePlanWorker={worker,cancel:()=>finish("求積法をキャンセルしました")};
   worker.onerror=e=>finish(e.message||"求積法Worker起動失敗");
   worker.onmessageerror=()=>finish("求積法Worker通信失敗");
   worker.onmessage=e=>{if(e.data.error)finish(e.data.error);else if(e.data.marks){onProgress(1);finish(null,e.data.marks)}else if(typeof e.data.progress==="number")onProgress(e.data.progress)};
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
// Reuse the native kernels; DOM, Canvas display, Blob reads and downloads remain web adapters.
replaceRange("function meanLength(","function formatMean(",`function meanLength(rows){return rust.mean_length(JSON.stringify(rows))??null}`);
replaceRange("function macroMIntercept(","function macroMArea(",`function macroMIntercept(um){return Number.isFinite(um)&&um>0?(rust.macro_m_intercept(um)??null):null}`);
replaceRange("function interceptCsvRows(","function planMetrics(",`function interceptCsvRows(rows,cal,extraGap,jpg){
 const overrides=rows.map(l=>l.unresolved?null:(l.used!==l.count||l.overlap?l.used:null));
 return JSON.parse(rust.intercept_report(JSON.stringify(rows),JSON.stringify(overrides),JSON.stringify(cal),cal?.label??"未校正",extraGap,jpg.width,jpg.height))
}
function planCsvRows(src,marks,cal,meta,jpg){
 const inside=marks.filter(m=>m.kind==="inside").length,edge=marks.filter(m=>m.kind==="edge").length;
 return JSON.parse(rust.plan_report(src.width,src.height,inside,edge,JSON.stringify(cal),cal?.label??"未校正",meta.origin,!!meta.verified,jpg.width,jpg.height))
}`);
replaceRange("function snap(p)","function strokeOpacity(",`function snap(p){return !$("snap").checked?{...p}:JSON.parse(rust.snap_endpoint(JSON.stringify(strokes),p.x,p.y,10/zoom))}`);
replaceRange("function validate(p)","$(\"image\").onchange=",`function validate(p){if(!source)throw Error("先に同じ元画像を開いてください");try{return JSON.parse(rust.workspace_validate(JSON.stringify(p),source.fingerprint,source.width,source.height))}catch(e){throw rustError(e)}}`);
replaceRange("const XLSX_NS=","async function exportResults(",`const XLSX_MIME="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
function runExportKernel(kind,args){
 return new Promise((resolve,reject)=>{
  let worker;try{worker=new Worker(new URL("./export-worker.js",import.meta.url),{type:"module"})}catch(e){reject(e);return;}
  const done=(error,data)=>{worker.terminate();error?reject(new Error(error)):resolve(data)};
  worker.onerror=e=>done(e.message||"出力Worker起動失敗");
  worker.onmessageerror=()=>done("出力Worker通信失敗");
  worker.onmessage=e=>done(e.data.error,e.data.bytes);
  try{worker.postMessage({kind,args})}catch(e){done(String(e))}
 })
}
async function makeReportXlsx(data,jpg,title,existing=null){
 if(existing&&existing.size>100*1024*1024)throw Error("既存XLSXは100MB以下");
 const bytes=await runExportKernel("xlsx",[JSON.stringify(data.map(r=>r.map(v=>String(v??"")))),new Uint8Array(await jpg.blob.arrayBuffer()),jpg.width,jpg.height,title,existing?new Uint8Array(await existing.arrayBuffer()):new Uint8Array()]);
 return new Blob([bytes],{type:XLSX_MIME})
}`);
replaceRange('$(\"svg\").onclick=', '$(\"png\").onclick=',`$("svg").onclick=()=>{if(!source||loading)return;try{download(new Blob([rust.boundary_svg(JSON.stringify(strokes),source.width,source.height)],{type:"image/svg+xml"}),".boundaries.svg")}catch(e){status("SVG出力失敗: "+String(e?.message||e))}};
async function png(composite){
 if(!source||loading||resultExportBusy)return;
 const src=source,name=src.name,trace=JSON.stringify(strokes),w=preview.width,h=preview.height;
 resultExportBusy=true;loading=true;controls();status("PNG生成中…");
 try{const rgba=composite?new Uint8Array(preview.getContext("2d").getImageData(0,0,w,h).data):new Uint8Array(w*h*4);
 const b=await runExportKernel("png",[rgba,w,h,trace,src.width,src.height]);
 download(new Blob([b],{type:"image/png"}),composite?".preview.png":".boundaries.preview.png",name);
 status("PNGのダウンロードを開始しました")
 }catch(e){status("PNG出力失敗: "+String(e?.message||e))}finally{resultExportBusy=false;loading=false;controls()}
}`);
replaceUnique('if(!calibration&&!window.confirm("未校正です。px単位で"+(format==="csv"?"CSV":"XLSX")+"とJPGを出力しますか？ ASTM粒度番号参考値は算出されません。"))return;', 'if(!calibration&&!window.confirm("未校正です。px単位で"+(format==="csv"?"CSVとJPG":"Excel")+"を出力しますか？ ASTM粒度番号参考値は算出されません。"))return;');
replaceUnique('status("測定結果の"+(format==="csv"?"CSV":"XLSX")+"・JPGを作成中…");','status("測定結果の"+(format==="csv"?"CSV・JPG":"Excel")+"を作成中…");');
replaceUnique('  download(jpg.blob,".jpg",filename+".jpg");\n  status((format==="csv"?"CSV":"XLSX")+"・JPGのダウンロードを開始しました。ブラウザの複数ファイル許可をご確認ください");','  if(format==="csv")download(jpg.blob,".jpg",filename+".jpg");\n  status(format==="csv"?"CSV・JPGのダウンロードを開始しました。ブラウザの複数ファイル許可をご確認ください":"Excelのダウンロードを開始しました（画像埋め込み済み）");');
// Original layout is retained; the following deliberate UI changes mirror the native version.
if(html.slice(0,html.indexOf('<script type="module">'))!==legacy.slice(0,legacy.indexOf(marker)))throw Error("Unexpected UI/template modification");
for(const id of ["measureXlsx","planXlsx"])html=html.replace(new RegExp('(<button id="'+id+'"[^>]*>)[^<]*(</button>)'),(_,a,b)=>a.replace(/title="[^"]*"/,'title="表と測定画像を同一シートに保存"')+"エクセル出力"+b);
for(const id of ["measureAppend","planAppend"])html=html.replace(new RegExp('(<button id="'+id+'"[^>]*>)[^<]*(</button>)'),"$1既存エクセルに追記$2");
replaceUnique('<label><input id="showMeasure" type="checkbox">測定線・交点表示</label>','<label class="measure-emphasis"><input id="showMeasure" type="checkbox">測定線・交点表示</label>');
replaceUnique('<button id="planAuto">画像全体から粒を検出</button>','<button id="planAuto">画像全体から粒を検出</button><button id="planCancel" hidden>計算をキャンセル</button><progress id="planProgress" max="100" value="0" hidden aria-label="求積法進捗"></progress>');
replaceUnique('const marks=await runRustPlan(trace,src.width,src.height,n=>status("求積法 原画像走査 "+Math.round(n*100)+"%"));','const marks=await runRustPlan(trace,src.width,src.height,n=>{ $("planProgress").value=Math.round(n*100);status("求積法 原画像走査 "+Math.round(n*100)+"%") });');
replaceUnique('cancel();planBusy=true;plan.visible=true;controls();','cancel();planBusy=true;plan.visible=true;$("planCancel").hidden=false;$("planProgress").hidden=false;$("planProgress").value=0;controls();');
replaceUnique('finally{planBusy=false;planChanged()}','finally{planBusy=false;$("planCancel").hidden=true;$("planProgress").hidden=true;planChanged()}');
replaceUnique('$("planAuto").onclick=()=>void autoPlan();','$("planAuto").onclick=()=>void autoPlan();$("planCancel").onclick=()=>activePlanWorker?.cancel();');
replaceUnique('</style>','\n.measure-emphasis{font-weight:bold;padding:5px 9px;border:1.5px solid #72b7ff;border-radius:5px;background:#263e58;color:#e6f2ff} .measure-emphasis:has(input:checked){background:#19456d} #planProgress{width:110px} #planCancel[hidden],#planProgress[hidden]{display:none}\n</style>');
mkdirSync(dist,{recursive:true});
writeFileSync(resolve(dist,"index.html"),html);
writeFileSync(resolve(dist,"plan-worker.js"),`import init,{plan_components_with_progress} from "./pkg/graintracer_rust.js";
self.onmessage=async e=>{try{await init();const {strokes,w,h}=e.data;self.postMessage({marks:JSON.parse(plan_components_with_progress(JSON.stringify(strokes),w,h,progress=>self.postMessage({progress})))})}catch(err){self.postMessage({error:err?.message||String(err)})}};
`);
writeFileSync(resolve(dist,"export-worker.js"),`import init,* as rust from "./pkg/graintracer_rust.js";
self.onmessage=async e=>{try{await init();const {kind,args}=e.data;const bytes=kind==="xlsx"?rust.report_xlsx(...args):kind==="png"?rust.boundary_png(...args):null;if(!bytes)throw Error("未対応出力");self.postMessage({bytes},[bytes.buffer])}catch(err){self.postMessage({error:err?.message||String(err)})}};
`);
const pj=resolve(pkg,"package.json");
if(existsSync(pj)){const p=JSON.parse(readFileSync(pj,"utf8"));p.type="module";writeFileSync(pj,JSON.stringify(p,null,2));}
const start=html.indexOf('<script type="module">')+'<script type="module">'.length;
const js=html.slice(start,html.indexOf("</script>",start));
const check=spawnSync(process.execPath,["--input-type=module","--check"],{input:js,encoding:"utf8"});
if(check.status!==0)throw Error(check.stderr);
console.log("Built parity UI: original HTML/CSS preserved; Rust measurement, image adjustment and line search active.");
