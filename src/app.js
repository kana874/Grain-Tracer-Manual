import {parseBmpHeader,decodeBmpPreview,computePreviewSize,decodeBmpRegion} from "./bmp.js";
import {discoverVsi,readVsiMeta,parseEts,decodeEtsRegion,closeEts} from "./vsi.js?v=0.2.1";
import {saveAutosave,loadAutosave} from "./storage.js";
import {fingerprintSource} from "./fingerprint.js";
import {QUALITY_DEFAULTS,QUALITY_LIMITS,normalizeQuality,adjustPixels,recommendColors} from "./imaging.js";
const $=id=>document.getElementById(id), canvas=$("view"), ctx=canvas.getContext("2d");
let ets=null,vsiChoices=[];
let tiffFile=null,tiffHeader=null,originalImageFile=null;
let resultExportBusy=false;
let bmpFile=null,bmpHeader=null,detail=null,detailKey='',detailTimer=0,detailAbort=null;
let selectedStroke=-1;
const RIBBON_KEY="GrainTracerManual.ribbon.v1",RIBBON_TABS=["file","draw","edit","view","quality","scale","measure","plan"];let ribbonTab="file",ribbonCollapsed=false;
let overlayPeekHidden=false, saveChain=Promise.resolve(), saveRevision=0;
const PREF_KEY="GrainTracerManual.preferences.v1";let hasPreferences=false, quality={...QUALITY_DEFAULTS},qualityTimer=0,qualityCache=new WeakMap();
let source=null, preview=null, strokes=[], undo=[], redo=[], tool="free", draft=null, drag=null, cursor=null, zoom=1, ox=0, oy=0, cssW=1,cssH=1,dpr=1, generation=0, timer=0, frame=0, loading=false;
const status=s=>{ $("status").textContent=s; $("notice").textContent=s; $("notice").title=s; $("notice").classList.toggle("error",/失敗|エラー|見つかりません|未対応/.test(s)); if(!source)$("empty").textContent=s; }, clamp=(v,a,b)=>Math.max(a,Math.min(b,v)), dist=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);

function strokeInterval(x0,d0,x1,d1,r,length){
 const eps=1e-9;
 if(Math.min(d0,d1)>r+eps||Math.max(d0,d1)<-r-eps)return null;
 let low=Infinity,high=-Infinity;
 function add(lo,hi){if(lo>hi+eps)return;low=Math.min(low,lo);high=Math.max(high,hi)}
 for(const [x,d] of [[x0,d0],[x1,d1]])if(Math.abs(d)<=r+eps){const w=Math.sqrt(Math.max(0,r*r-d*d));add(x-w,x+w)}
 const dx=x1-x0,dy=d1-d0,l2=dx*dx+dy*dy;
 if(l2>eps*eps){
  let lo=-Infinity,hi=Infinity,ok=true;
  // a*z+b is bounded on the strip; z = x-x0.
  function restrict(a,b,min,max){
   if(Math.abs(a)<eps){if(b<min-eps||b>max+eps)ok=false;return}
   const u=(min-b)/a,v=(max-b)/a;lo=Math.max(lo,Math.min(u,v));hi=Math.min(hi,Math.max(u,v));
  }
  restrict(dx,-dy*d0,0,l2);
  const extent=r*Math.sqrt(l2);
  restrict(-dy,-dx*d0,-extent,extent);
  if(ok&&lo<=hi+eps)add(x0+lo,x0+hi);
 }
 low=Math.max(0,low);high=Math.min(length,high);
 return low<=high+eps?[low,high]:null;
}
function measureIntersections(strokes,width,height,tolerance=0){
 const eps=1e-6,gap=Math.max(0,Number.isFinite(tolerance)?tolerance:0);
 return [0,1,2,3,4,5].map(i=>{
  const vertical=i>=3,axis=vertical?"x":"y",other=vertical?"y":"x",position=(vertical?width:height)*(i%3+1)/4,length=vertical?height:width;
  const bands=[];let overlap=false,rawHits=0;
  for(const stroke of strokes){
   // Use stored original-image stroke width, independent of zoom and opacity.
   const radius=Number.isFinite(stroke.width)&&stroke.width>0?stroke.width/2:0;
   for(let j=1;j<stroke.points.length;j++){
    const a=stroke.points[j-1],b=stroke.points[j],da=a[axis]-position,db=b[axis]-position;
    if(Math.min(da,db)>radius+eps||Math.max(da,db)<-radius-eps)continue;
    if(Math.abs(da)<=eps&&Math.abs(db)<=eps&&Math.abs(a[other]-b[other])>eps)overlap=true;
    let hit=null;
    if(!(Math.abs(da)<=eps&&Math.abs(db)<=eps)&&!((da>eps&&db>eps)||(da< -eps&&db< -eps))){
     const t=Math.abs(da)<=eps?0:Math.abs(db)<=eps?1:da/(da-db);
     if(t>=0&&t<=1){const q=a[other]+(b[other]-a[other])*t;if(q>=-eps&&q<=length+eps){hit=Math.max(0,Math.min(length,q));rawHits++}}
    }
    const range=strokeInterval(a[other],da,b[other],db,radius,length);
    if(range)bands.push({lo:range[0],hi:range[1],hit});
    else if(hit!==null)bands.push({lo:hit,hi:hit,hit});
   }
  }
  bands.sort((a,b)=>a.lo-b.lo||a.hi-b.hi);
  const groups=[];
  for(const band of bands){
   let g=groups.at(-1);
   if(!g||band.lo>g.hi+gap+eps){g={lo:band.lo,hi:band.hi,centers:[]};groups.push(g)}
   else g.hi=Math.max(g.hi,band.hi);
   if(band.hit!==null)g.centers.push(band.hit);
  }
  // A purely painted fringe without an actual centerline crossing is not a new intercept.
  // Multiple crossings inside a continuous band represent one visible boundary.
  const hits=[];let count=0;
  for(const g of groups){
   if(!g.centers.length)continue;
   const first=g.centers.some(q=>q<=eps),last=g.centers.some(q=>q>=length-eps);
   const interior=g.centers.some(q=>q>eps&&q<length-eps);
   const weight=interior?1:.5;
   const center=interior?g.centers.reduce((n,q)=>n+q,0)/g.centers.length:first?0:length;
   hits.push(center);count+=weight;
  }
  return {name:(vertical?"V":"H")+(i%3+1),vertical,position,length,hits,merged:rawHits-hits.length,count,overlap};
 });
}

function physicalUnitFactor(unit){
 const s=String(unit??"").replace(/\0/g,"").trim().toLowerCase().replace(/μ/g,"µ").replace(/\s/g,"");
 return ({"µm":1,"um":1,"micrometer":1,"micrometre":1,"micron":1,"10^-6m^1":1,"10^-6m":1,"nm":.001,"10^-9m^1":.001,"mm":1000,"10^-3m^1":1000,"m":1e6,"10^0m^1":1e6})[s]??null;
}
async function tiffRead(file,offset,size){
 if(!Number.isSafeInteger(offset)||!Number.isSafeInteger(size)||offset<0||size<0||offset+size>file.size||size>64*1024*1024)throw Error("TIFFデータ範囲が不正／未対応");
 return new DataView(await file.slice(offset,offset+size).arrayBuffer());
}
async function parseTiff(file){
 const head=await tiffRead(file,0,8),le=head.getUint16(0,false)===0x4949;
 if(!le&&head.getUint16(0,false)!==0x4d4d)throw Error("TIFFヘッダー不正");
 if(head.getUint16(2,le)!==42)throw Error("Classic TIFFのみ対応（BigTIFFは未対応）");
 const off=head.getUint32(4,le),count=(await tiffRead(file,off,2)).getUint16(0,le);
 if(!count||count>4096)throw Error("TIFF IFD不正");
 const ifd=await tiffRead(file,off+2,count*12+4),tags=new Map();
 const next=ifd.getUint32(count*12,le);
 for(let j=0;j<count;j++){let p=j*12;tags.set(ifd.getUint16(p,le),{type:ifd.getUint16(p+2,le),n:ifd.getUint32(p+4,le),p:p+8})}
 async function values(tag){
  const t=tags.get(tag);if(!t)return [];
  const size=({1:1,2:1,3:2,4:4})[t.type];if(!size||t.n>16*1024*1024)throw Error("TIFFタグ形式未対応: "+tag);
  const bytes=t.n*size,v=bytes<=4?new DataView(ifd.buffer,ifd.byteOffset+t.p,4):await tiffRead(file,ifd.getUint32(t.p,le),bytes);
  if(t.type===2)return new TextDecoder().decode(new Uint8Array(v.buffer,v.byteOffset,t.n)).replace(/\0+$/,"");
  return Array.from({length:t.n},(_,j)=>size===1?v.getUint8(j):size===2?v.getUint16(j*2,le):v.getUint32(j*4,le));
 }
 const one=async(tag,fallback)=>{const a=await values(tag);return a[0]??fallback};
 const width=await one(256,0),height=await one(257,0),compression=await one(259,1),photo=await one(262,-1),channels=await one(277,1),bits=await values(258),planar=await one(284,1),orientation=await one(274,1),rowsPerStrip=await one(278,height),predictor=await one(317,1),sampleFormat=await values(339);
 if(!width||!height||width>1e7||height>1e7||!rowsPerStrip||compression!==1||planar!==1||orientation!==1||predictor!==1||!bits.length||bits.some(b=>b!==8)||sampleFormat.some(b=>b!==1)||!((channels===3&&photo===2)||(channels===1&&[0,1].includes(photo))))throw Error("TIFFは非圧縮8bit RGB/グレー・ストリップ・通常方向のみ対応");
 const offsets=await values(273),byteCounts=await values(279),strips=Math.ceil(height/rowsPerStrip),rowBytes=width*channels;
 if(offsets.length!==strips||byteCounts.length!==strips||rowBytes>64*1024*1024||offsets.some((o,i)=>!Number.isSafeInteger(o)||o<8||byteCounts[i]<Math.min(rowsPerStrip,height-i*rowsPerStrip)*rowBytes||o+byteCounts[i]>file.size))throw Error("TIFFストリップ範囲が不正");
 let autoCalibration=null;
 try{
  const description=await values(270);
  if(typeof description==="string"&&/<(?:\w+:)?OME[\s>]/.test(description)){
   const doc=new DOMParser().parseFromString(description,"application/xml");
   const root=doc.documentElement;
   if(root.localName==="OME"&&!doc.getElementsByTagName("parsererror").length){
    const images=Array.from(doc.getElementsByTagNameNS("*","Image"));
    // Only a single matching image/plane can identify calibration without guessing.
    if(images.length===1&&!next){
     const px=images[0].getElementsByTagNameNS("*","Pixels")[0];
     if(px&&Number(px.getAttribute("SizeX"))===width&&Number(px.getAttribute("SizeY"))===height){
      const x=Number(px.getAttribute("PhysicalSizeX"))*physicalUnitFactor(px.getAttribute("PhysicalSizeXUnit")||"µm");
      const y=Number(px.getAttribute("PhysicalSizeY"))*physicalUnitFactor(px.getAttribute("PhysicalSizeYUnit")||"µm");
      if(validCalibration({x,y}))autoCalibration={x,y,label:"OME-TIFFメタデータ"};
     }
    }
   }
  }
 }catch(e){/* absent/unreadable calibration never prevents valid pixel decoding */}
 return {width,height,bitDepth:channels*8,channels,photo,rowsPerStrip,rowBytes,offsets,autoCalibration};
}
async function decodeTiffRegion(file,h,rect,maxW,maxH,signal,onProgress=()=>{}){
 const x=Math.max(0,Math.floor(rect.x)),y=Math.max(0,Math.floor(rect.y)),w=Math.min(h.width-x,Math.ceil(rect.width)),height=Math.min(h.height-y,Math.ceil(rect.height));
 if(w<1||height<1)return null;
 const p=computePreviewSize(w,height,maxW,maxH),out=new ImageData(p.width,p.height);
 let cache=null,cacheStart=-1,cacheEnd=-1;
 for(let j=0;j<p.height;j++){
  if(signal?.aborted)throw new DOMException("Aborted","AbortError");
  const sy=y+Math.min(height-1,Math.floor((j+.5)*height/p.height)),strip=Math.floor(sy/h.rowsPerStrip),stripStart=strip*h.rowsPerStrip;
  if(sy<cacheStart||sy>=cacheEnd){
   const n=Math.min(Math.max(1,Math.floor(4*1024*1024/h.rowBytes)),Math.min(h.rowsPerStrip,h.height-stripStart)-(sy-stripStart));
   const v=await tiffRead(file,h.offsets[strip]+(sy-stripStart)*h.rowBytes,n*h.rowBytes);
   cache=new Uint8Array(v.buffer,v.byteOffset,v.byteLength);cacheStart=sy;cacheEnd=sy+n;
  }
  for(let i=0;i<p.width;i++){
   const sx=x+Math.min(w-1,Math.floor((i+.5)*w/p.width)),src=(sy-cacheStart)*h.rowBytes+sx*h.channels,dst=(j*p.width+i)*4;
   if(h.channels===3){out.data[dst]=cache[src];out.data[dst+1]=cache[src+1];out.data[dst+2]=cache[src+2]}else{const v=h.photo===0?255-cache[src]:cache[src];out.data[dst]=out.data[dst+1]=out.data[dst+2]=v}out.data[dst+3]=255;
  }
  if(j%32===0)onProgress(j/p.height);
 }
 onProgress(1);return {x,y,width:w,height,imageData:out};
}

const DEFAULT_CALIBRATION=0.684949047;
let autoCalibration=null,scalePicking=false,scalePoints=[];
let mergeTolerance=0;
let calibration=null,measureVisible=false,measureCache=null,measureOverrides=Array(6).fill(null);
function validCalibration(c){return c&&Number.isFinite(c.x)&&c.x>0&&Number.isFinite(c.y)&&c.y>0}
function setCalibration(c){calibration=validCalibration(c)?{x:c.x,y:c.y,label:typeof c.label==="string"?c.label:"手動入力"}:null;$("calX").value=calibration?.x??"";$("calY").value=calibration?.y??""}
function resetMeasurement(){resetPlan();mergeTolerance=0;$("mergeTolerance").value=mergeTolerance;stopScalePick();setCalibration(autoCalibration);measureVisible=false;$("showMeasure").checked=false;measureOverrides=Array(6).fill(null);measureCache=null}
function restoreMeasurement(p){const m=p?.measurement;mergeTolerance=Number.isFinite(m?.mergeTolerance)&&m.mergeTolerance>=0&&m.mergeTolerance<=100?m.mergeTolerance:0;$("mergeTolerance").value=mergeTolerance;setCalibration(m?.calibration??autoCalibration);measureVisible=!!m?.visible;$("showMeasure").checked=measureVisible;measureOverrides=Array.from({length:6},(_,i)=>Number.isFinite(m?.overrides?.[i])&&m.overrides[i]>=0?m.overrides[i]:null);measureCache=null;restorePlan(p);updateMeasurement()}
function getMeasurement(){if(!source)return [];if(!measureCache||measureCache.strokes!==strokes||measureCache.source!==source)measureCache={strokes,source,lines:measureIntersections(strokes,source.width,source.height,mergeTolerance)};return measureCache.lines}
function measurementRows(){return getMeasurement().map((l,i)=>({...l,used:measureOverrides[i]??l.count,actual:calibration?l.length*(l.vertical?calibration.y:calibration.x):l.length,unresolved:l.overlap&&measureOverrides[i]===null}))}
function meanLength(rows){const count=rows.reduce((n,l)=>n+l.used,0);return count>0&&!rows.some(l=>l.unresolved)?rows.reduce((n,l)=>n+l.actual,0)/count:null}
function formatMean(v){return v===null?"—":v.toFixed(2)+(calibration?" µm":" px")}
function formatMacro(v){const m=calibration?macroMIntercept(v):null;return m===null?"":" / M "+m.toFixed(2)}
function updateMeasurement(){
 updatePlan();const enabled=!!source&&!loading;
 for(const id of ["calX","calY","applyCal","presetCal","clearCal","showMeasure","measureCsv","resetCounts","scalePick","scaleLength","scaleUnit","mergeTolerance"])$(id).disabled=!enabled;
 $("measureCsv").disabled=!enabled||resultExportBusy;$("autoCal").disabled=!enabled||!validCalibration(autoCalibration);$("scaleApply").disabled=!enabled||!scalePicking||scalePoints.length!==2;$("scaleCancel").disabled=!scalePicking;$("scaleStatus").textContent=scalePicking?(scalePoints.length===2?"選択距離 "+dist(scalePoints[0],scalePoints[1]).toFixed(2)+" px":"スケールバーの"+(scalePoints.length+1)+"点目をクリック"):"スケールバー校正（正方画素を仮定）";
 $("calStatus").textContent=calibration?"校正: "+calibration.label+"（X "+calibration.x+" / Y "+calibration.y+" µm/px）":"未校正（pxのみ）";
 const sharedStatus=calibration?"校正済み：X "+Number(calibration.x.toPrecision(8))+" / Y "+Number(calibration.y.toPrecision(8))+" µm/px":"未校正（pxのみ・M値なし）";
 for(const id of ["measureCalStatus","planCalStatus"]){$(id).textContent=sharedStatus;$(id).title=$("calStatus").textContent}
 const rows=measurementRows(),unit=calibration?"µm":"px";
 const warning=source?.format==="vsi-ets"&&(source.sizeSource==="tile-grid"||!source.originKnown)?" ｜ VSI寸法・原点要確認":"";
 $("measureSummary").textContent=rows.length?"全方向 "+formatMean(meanLength(rows))+formatMacro(meanLength(rows))+" ｜ 横 "+formatMean(meanLength(rows.slice(0,3)))+formatMacro(meanLength(rows.slice(0,3)))+" ｜ 縦 "+formatMean(meanLength(rows.slice(3)))+formatMacro(meanLength(rows.slice(3)))+" ｜ 合計 "+rows.reduce((n,l)=>n+l.used,0)+" 交点"+warning:"画像を開いてください";
 for(let i=0;i<6;i++){
  const l=rows[i],input=$("count"+i);
  input.disabled=!enabled;input.value=measureOverrides[i]??"";
  $("result"+i).textContent=l?l.name+" ｜ 平均 "+formatMean(meanLength([l]))+formatMacro(meanLength([l])):"—";$("lineInfo"+i).textContent=l?"長さ "+l.actual.toFixed(2)+" "+unit+" / 交点 "+l.used+(l.used!==l.count?" (自動 "+l.count+")":"")+(l.merged?" / 統合 "+l.merged:"")+(l.overlap?" / 重なり":""):"";
 }
 $("measureWarning").textContent=rows.length?(rows.some(l=>l.unresolved)?"測定線と粒界の重なりあり。補正交点数を入力してください。":"自動交点は幾何学的集計です。三重点・接触・未トレース粒界を目視確認してください。"+(rows.reduce((n,l)=>n+l.used,0)<50?" 合計50交点未満。":"")):"";
}
function drawMeasurement(c){
 if(!measureVisible||overlayPeekHidden||!source)return;
 c.save();c.globalAlpha=1;c.lineWidth=1.5/zoom;
 for(const l of getMeasurement()){
  c.lineWidth=1.5/zoom;c.strokeStyle=l.vertical?"#42c5ff":"#ffdc48";c.setLineDash([7/zoom,4/zoom]);c.beginPath();
  if(l.vertical){c.moveTo(l.position,0);c.lineTo(l.position,l.length)}else{c.moveTo(0,l.position);c.lineTo(l.length,l.position)}c.stroke();
  c.setLineDash([]);c.fillStyle="#ff4040";c.strokeStyle="#ffffff";c.lineWidth=1/zoom;
  for(const q of l.hits){c.beginPath();c.arc(l.vertical?l.position:q,l.vertical?q:l.position,3/zoom,0,Math.PI*2);c.fill();c.stroke()}
 }
 c.restore();
}
function resetCorrections(){measureOverrides=Array(6).fill(null);measureCache=null}
function calibrationChanged(c){setCalibration(c);updateMeasurement();autosave();draw()}
$("applyCal").onclick=()=>{const x=Number($("calX").value),y=Number($("calY").value);if(!validCalibration({x,y})){status("校正値はX・Yとも正の数を入力してください");return}calibrationChanged({x,y,label:"手動入力"})};
$("presetCal").onclick=()=>{calibrationChanged({x:DEFAULT_CALIBRATION,y:DEFAULT_CALIBRATION,label:"5×参照プリセット（撮影条件の一致要確認）"});status("参照校正値を適用しました。同じ撮影条件・出力倍率か確認してください")};
$("clearCal").onclick=()=>calibrationChanged(null);
$("autoCal").onclick=()=>{if(validCalibration(autoCalibration))calibrationChanged(autoCalibration)};
function stopScalePick(){scalePicking=false;scalePoints=[];canvas.style.cursor=tool==="pan"?"grab":tool==="select"?"default":"crosshair"}
$("scalePick").onclick=()=>{if(!source||loading)return;cancel();scalePicking=true;scalePoints=[];canvas.style.cursor="crosshair";controls();status("スケールバー両端を左クリックしてください。中ボタン・ホイールで移動・拡大可能")};
$("scaleCancel").onclick=()=>{stopScalePick();controls()};
$("scaleApply").onclick=()=>{if(!source||loading||scalePoints.length!==2)return;const length=Number($("scaleLength").value)*($("scaleUnit").value==="mm"?1000:1),pixels=dist(scalePoints[0],scalePoints[1]);if(!Number.isFinite(length)||length<=0||pixels<1){status("実長は正の値、2点の距離は1 px以上にしてください");return}const value=length/pixels;stopScalePick();calibrationChanged({x:value,y:value,label:"スケールバー2点校正（正方画素）"});status("スケールバー校正を適用しました")};
function drawScalePick(c){if(!scalePicking||!scalePoints.length)return;c.save();c.globalAlpha=1;c.lineWidth=2/zoom;c.strokeStyle="#00ffb3";c.fillStyle="#00ffb3";if(scalePoints.length===2){c.beginPath();c.moveTo(scalePoints[0].x,scalePoints[0].y);c.lineTo(scalePoints[1].x,scalePoints[1].y);c.stroke()}for(const p of scalePoints){c.beginPath();c.arc(p.x,p.y,4/zoom,0,Math.PI*2);c.fill()}c.restore()}

$("showMeasure").onchange=()=>{measureVisible=$("showMeasure").checked;draw();autosave()};
$("resetCounts").onclick=()=>{resetCorrections();updateMeasurement();autosave();draw()};
$("mergeTolerance").onchange=()=>{const raw=$("mergeTolerance").value.trim(),n=Number(raw);if(!raw||!Number.isFinite(n)||n<0||n>100){$("mergeTolerance").value=mergeTolerance;status("追加統合距離は0〜100 pxで指定してください");return}mergeTolerance=n;resetCorrections();updateMeasurement();autosave();draw()};
for(let i=0;i<6;i++)$("count"+i).onchange=()=>{const s=$("count"+i).value.trim(),n=Number(s);if(s!==""&&(!Number.isFinite(n)||n<0)){status("補正交点数は0以上の数を入力してください");updateMeasurement();return}measureOverrides[i]=s===""?null:n;updateMeasurement();autosave()};
$("measureCsv").onclick=()=>void exportResults("intercept");

function macroMIntercept(um){return Number.isFinite(um)&&um>0?2*Math.log2(32000/um):null}
function macroMArea(density){return Number.isFinite(density)&&density>0?1+Math.log2(density*25.4**2):null}
function csvText(rows){return "\ufeff"+rows.map(r=>r.map(v=>'"'+String(v??"").replace(/"/g,'""')+'"').join(",")).join("\r\n")+"\r\n"}
function resultStem(src){return (src.vsiName||src.name).replace(/\.[^.]+$/,"")+"_測定結果"}
function interceptCsvRows(rows,cal,extraGap,jpg){
 const unit=cal?"µm":"px";
 const headers=["測定線","測定線実長 ["+unit+"]","採用交点数 [個]","平均切片長 ["+unit+"]","ASTM粒度番号参考値 [M]","測定線長さ [px]","自動交点数 [個]","測定線との重なり","X方向校正値 [µm/px]","Y方向校正値 [µm/px]","校正値の取得元","追加統合距離 [px]","統合交点数 [個]","重複判定方式","測定方式","出力画像幅 [px]","出力画像高さ [px]"];
 function row(name,r){
  const count=r.reduce((n,l)=>n+l.used,0),length=r.reduce((n,l)=>n+l.actual,0),mean=meanLength(r);
  return [name,length,count,mean,cal?macroMIntercept(mean):null,r.reduce((n,l)=>n+l.length,0),r.reduce((n,l)=>n+l.count,0),r.some(l=>l.overlap)?"あり":"なし",cal?.x,cal?.y,cal?.label??"未校正",extraGap,r.reduce((n,l)=>n+l.merged,0),"線幅による描画領域の統合","切片法",jpg.width,jpg.height];
 }
 return [headers,...rows.map(l=>row((l.vertical?"縦":"横")+"測定線"+l.name.slice(1),[l])),row("横方向平均",rows.slice(0,3)),row("縦方向平均",rows.slice(3)),row("全体平均",rows)];
}
function planCsvRows(src,marks,cal,meta,jpg){
 const m=planMetrics(src.width,src.height,marks,cal),unit=cal?"µm":"px";
 return [["測定範囲","測定面積 ["+unit+"²]","換算粒数 [個]","円相当径 ["+unit+"]","ASTM粒度番号参考値 [M]","平均粒面積 ["+unit+"²]","粒数密度 [個/mm²]","内部粒数 [個]","端部粒数 [個]","X方向校正値 [µm/px]","Y方向校正値 [µm/px]","校正値の取得元","原画像幅 [px]","原画像高さ [px]","計数方法","目視確認状態","解析解像度 [px]","測定方式","出力画像幅 [px]","出力画像高さ [px]"],
 ["画像全体",m.area,m.effective,m.ecd,m.M,m.avg,m.density,m.inside,m.edge,cal?.x,cal?.y,cal?.label??"未校正",src.width,src.height,({auto:"自動検出",manual:"手動計数",edited:"自動検出＋手動補正"})[meta.origin]??"不明",meta.verified?"確認済み":"未確認",meta.raster??"","求積法（内部1・端部0.5）",jpg.width,jpg.height]];
}
function planMetrics(width,height,marks,cal){
 const inside=marks.filter(m=>m.kind==="inside").length,edge=marks.filter(m=>m.kind==="edge").length,effective=inside+edge/2,area=width*height*(cal?cal.x*cal.y:1);
 const avg=effective>0?area/effective:null,density=avg!==null&&cal?1e6/avg:null;
 return {inside,edge,effective,area,avg,ecd:avg===null?null:Math.sqrt(4*avg/Math.PI),density,M:macroMArea(density)};
}
function planComponents(strokes,w,h,onProgress=()=>{}){
 const eps=1e-9;
 if(!Number.isSafeInteger(w)||!Number.isSafeInteger(h)||w<1||h<1||h>100000||w>100000)throw Error("原画像走査の寸法上限（各100,000 px）を超えています");
 const segments=[];
 for(const s of strokes){
  const radius=(Number.isFinite(s.width)&&s.width>0?s.width:1)/2;
  for(let j=1;j<s.points.length;j++){
   const a=s.points[j-1],b=s.points[j];
   const first=Math.max(0,Math.ceil(Math.min(a.y,b.y)-radius-.5-eps)),last=Math.min(h-1,Math.floor(Math.max(a.y,b.y)+radius-.5+eps));
   if(first<=last)segments.push({a,b,radius,first,last});
  }
 }
 segments.sort((a,b)=>a.first-b.first);
 let active=[],next=0,prev=[],work=0;
 const labels=[];
 function root(a){let r=a;while(r.parent!==r)r=r.parent;while(a.parent!==a){const n=a.parent;a.parent=r;a=n}return r}
 function prefer(a,b){return a.span>b.span||a.span===b.span&&Math.abs(a.y-h/2)<Math.abs(b.y-h/2)}
 function join(a,b){
  a=root(a);b=root(b);if(a===b)return a;
  if(a.area<b.area)[a,b]=[b,a];b.parent=a;a.area+=b.area;a.edge=a.edge||b.edge;
  if(prefer(b,a)){a.span=b.span;a.x=b.x;a.y=b.y}
  return a;
 }
 function newLabel(){
  if(labels.length>=1000000)throw Error("領域数が上限を超えました。粒界の描画を確認してください");
  const a={parent:null,edge:false,area:0,span:0,x:0,y:0};a.parent=a;labels.push(a);return a;
 }
 for(let y=0;y<h;y++){
  active=active.filter(s=>s.last>=y);
  while(next<segments.length&&segments[next].first<=y)active.push(segments[next++]);
  work+=active.length;if(work>50000000)throw Error("粒界の走査量が上限を超えました");
  const blocked=[];
  for(const s of active){
   const r=strokeInterval(s.a.x,s.a.y-y-.5,s.b.x,s.b.y-y-.5,s.radius,w);
   if(!r)continue;
   // Cover every original-image pixel column touched by the interval at y+0.5.
   const lo=Math.max(0,Math.min(w-1,Math.floor(r[0]+eps))),hi=Math.max(0,Math.min(w-1,Math.ceil(r[1]-eps)-1));
   blocked.push([lo,Math.max(lo,hi)]);
  }
  blocked.sort((a,b)=>a[0]-b[0]||a[1]-b[1]);
  const occupied=[];
  for(const b of blocked){const a=occupied.at(-1);if(a&&b[0]<=a[1]+1)a[1]=Math.max(a[1],b[1]);else occupied.push(b)}
  const curr=[];let start=0,pi=0;
  function free(lo,hi){
   if(lo>hi)return;
   while(pi<prev.length&&prev[pi].hi<lo)pi++;
   let label=null;
   for(let k=pi;k<prev.length&&prev[k].lo<=hi;k++)label=label?join(label,prev[k].label):root(prev[k].label);
   label=label?root(label):newLabel();
   const span=hi-lo+1,point={span,x:(lo+hi+1)/2,y:y+.5};
   label.area+=span;label.edge=label.edge||lo===0||hi===w-1||y===0||y===h-1;
   if(prefer(point,label)){label.span=span;label.x=point.x;label.y=point.y}
   curr.push({lo,hi,label});
  }
  for(const b of occupied){free(start,b[0]-1);start=b[1]+1}
  free(start,w-1);prev=curr;
  if(y%128===0)onProgress(y/h);
 }
 onProgress(1);
 return labels.filter(a=>a.parent===a&&a.area>0).map(a=>({x:a.x,y:a.y,kind:a.edge?"edge":"inside"}));
}
function newPlan(){return {scope:"full-image-v1",visible:false,marks:[],origin:"manual",verified:false,stale:false,raster:null}}
let plan=newPlan(),planMode=null,planStrokes=null,planBusy=false;
function resetPlan(){plan=newPlan();planMode=null;planStrokes=null;planBusy=false}
function restorePlan(p){
 resetPlan();const q=p?.planimetric;if(!q||!source)return;
 if(q.scope!=="full-image-v1"){plan.visible=!!q.visible;return} // Legacy circle markers are incompatible with full-image measurement.
 plan.visible=!!q.visible;plan.origin=q.origin==="auto"?"auto":q.origin==="edited"?"edited":"manual";
 plan.verified=!!q.verified;plan.stale=!!q.stale;plan.raster=typeof q.raster==="string"?q.raster:null;
 plan.marks=Array.isArray(q.marks)?q.marks.filter(m=>m&&["inside","edge"].includes(m.kind)&&Number.isFinite(m.x)&&Number.isFinite(m.y)&&m.x>=0&&m.y>=0&&m.x<=source.width&&m.y<=source.height).map(m=>({x:m.x,y:m.y,kind:m.kind})):[];
 if(plan.marks.length)planStrokes=strokes;
}
function invalidatePlan(){
 if(plan.marks.length&&planStrokes!==strokes){plan.stale=true;plan.verified=false}
}
function planChanged(){updatePlan();autosave();draw()}
function stopPlanMode(){planMode=null}
function clearPlanMarks(){plan.marks=[];plan.origin="manual";plan.verified=false;plan.stale=false;plan.raster=null;planStrokes=null}
function updatePlan(){
 invalidatePlan();
 const enabled=!!source&&!loading&&!planBusy;
 for(const id of ["planShow","planAuto","planInside","planEdge","planRemove","planStop","planClear","planVerify","planCsv"])$(id).disabled=!enabled;
 $("planAuto").disabled=!enabled||!strokes.length;$("planRemove").disabled=!enabled||!plan.marks.length;$("planClear").disabled=!enabled||!plan.marks.length;$("planVerify").disabled=!enabled||!plan.marks.length||plan.stale;$("planCsv").disabled=!enabled||!plan.marks.length||plan.stale||resultExportBusy;$("planStop").disabled=!planMode;
 $("planShow").checked=plan.visible;
 for(const [id,mode] of [["planInside","inside"],["planEdge","edge"],["planRemove","remove"]])$(id).classList.toggle("active",planMode===mode);
 const m=source?planMetrics(source.width,source.height,plan.marks,calibration):null,unit=calibration?"µm":"px",fmt=v=>v===null?"—":v.toLocaleString("ja-JP",{maximumFractionDigits:3});
 $("planCounts").textContent=m?"内部 "+m.inside+" ｜ 境界 "+m.edge+" ｜ 換算粒数 "+fmt(m.effective):"画像を開いてください";
 $("planArea").textContent=m?"測定面積 "+fmt(m.area)+" "+unit+"²":"—";
 $("planMeanArea").textContent=m&&!plan.stale?"平均粒面積 "+fmt(m.avg)+" "+unit+"²":"平均粒面積 —";
 $("planEcd").textContent=m&&!plan.stale?"円相当径 "+fmt(m.ecd)+" "+unit:"円相当径 —";
 $("planDensity").textContent=m&&calibration&&!plan.stale?"粒数密度 "+fmt(m.density)+" 個/mm² ｜ 参考 M "+fmt(m.M):"粒数密度・M —";
 const action={inside:"粒界線だけで閉じた粒の中をクリック",edge:"画像の四辺に接する粒の中をクリック",remove:"削除するマーカーをクリック"}[planMode];
 const flags=[planBusy?"自動検出中":action,plan.stale?"粒界変更あり：再検出してください":plan.marks.length?(plan.verified?"目視確認済み":"暫定結果：粒界とマーカーを目視確認"):null,plan.raster?"原画像走査 "+plan.raster:null,m&&m.effective>0&&m.effective<50?"少数粒：追加視野を検討":null];
 $("planStatus").textContent=flags.filter(Boolean).join(" ｜ ")||"画像全域：内部粒1、画像端に接する粒0.5（角も0.5）。校正はスケール設定タブで共通設定。";
}
function drawPlan(c){
 if(!source||!plan.visible)return;
 c.save();c.globalAlpha=1;
 for(const m of plan.marks){c.fillStyle=m.kind==="inside"?"#16b865":"#ffae30";c.strokeStyle="white";c.lineWidth=1/zoom;c.beginPath();c.arc(m.x,m.y,4/zoom,0,Math.PI*2);c.fill();c.stroke()}
 c.restore();
}
function startPlanMode(mode){
 if(!source||loading||planBusy)return;
 cancel();plan.visible=true;planMode=mode;canvas.style.cursor="crosshair";controls();autosave();
}
function planClick(q){
 if(planMode==="remove"){
  let best=-1,d=12/zoom;for(let i=0;i<plan.marks.length;i++){const n=dist(q,plan.marks[i]);if(n<d){best=i;d=n}}
  if(best>=0){plan.marks=plan.marks.filter((_,i)=>i!==best);plan.verified=false;if(plan.origin==="auto")plan.origin="edited";planChanged()}return;
 }
 if(plan.stale){status("粒界が変更されています。再検出またはマーカーをリセットしてください");return}
 // Clicking an existing marker changes its classification instead of adding it twice.
 const existing=plan.marks.findIndex(m=>dist(q,m)<=6/zoom);
 if(existing>=0){plan.marks=plan.marks.map((m,i)=>i===existing?{...m,kind:planMode}:m)}else plan.marks=[...plan.marks,{x:q.x,y:q.y,kind:planMode}];
 if(plan.origin==="auto")plan.origin="edited";planStrokes=strokes;plan.verified=false;planChanged();
}
async function autoPlan(){
 if(!source||loading||planBusy||!strokes.length)return;
 if(plan.marks.length&&!window.confirm("現在の求積法マーカーを自動検出結果で置き換えますか？"))return;
 cancel();planBusy=true;plan.visible=true;controls();
 const src=source,trace=strokes;
 try{
  // Yield once so the browser can display the busy state before bounded computation.
  await new Promise(r=>setTimeout(r,0));
  if(source!==src||strokes!==trace)return;
  const marks=planComponents(trace,src.width,src.height,n=>status("求積法 原画像走査 "+Math.round(n*100)+"%"));
  if(source!==src||strokes!==trace)return;
  plan.marks=marks;plan.origin="auto";plan.verified=false;plan.stale=false;plan.raster=src.width+"×"+src.height+" px";planStrokes=trace;
  status("求積法の暫定検出 "+marks.length+" 粒：閉じていない粒界・微小粒・誤分割を目視確認してください");
 }catch(e){status("求積法の自動検出失敗: "+e.message)}
 finally{planBusy=false;planChanged()}
}
$("planShow").onchange=()=>{plan.visible=$("planShow").checked;if(!plan.visible)stopPlanMode();planChanged()};
$("planInside").onclick=()=>startPlanMode("inside");$("planEdge").onclick=()=>startPlanMode("edge");$("planRemove").onclick=()=>startPlanMode("remove");
$("planStop").onclick=()=>{stopPlanMode();controls()};
$("planClear").onclick=()=>{if(!plan.marks.length||window.confirm("求積法のマーカーだけをリセットしますか？")){clearPlanMarks();planChanged()}};
$("planAuto").onclick=()=>void autoPlan();
$("planVerify").onclick=()=>{if(plan.marks.length&&!plan.stale){plan.verified=true;stopPlanMode();planChanged()}};
$("planCsv").onclick=()=>void exportResults("plan");

const style=()=>({color:$("color").value,width:clamp(Number($("width").value)||1,1,100),opacity:clamp(Number($("strokeAlpha").value)/100,0,1)});
const point=e=>{const r=canvas.getBoundingClientRect();return {x:e.clientX-r.left,y:e.clientY-r.top}};
const world=p=>({x:clamp((p.x-ox)/zoom,0,source.width),y:clamp((p.y-oy)/zoom,0,source.height)});
const inside=p=>p.x>=ox&&p.y>=oy&&p.x<=ox+source.width*zoom&&p.y<=oy+source.height*zoom;
function snap(p){if(!$("snap").checked)return p;let best=p,d=10/zoom;for(const s of strokes){for(const q of [s.points[0],s.points.at(-1)]){const n=dist(p,q);if(n<d){d=n;best=q}}}return {...best}}
function strokeOpacity(s){return Number.isFinite(s.opacity)?clamp(s.opacity,0,1):1}
function path(c,s){if(!s.points.length)return;const originalAlpha=c.globalAlpha;c.globalAlpha=originalAlpha*strokeOpacity(s);c.strokeStyle=s.color;c.fillStyle=s.color;c.lineWidth=s.width;c.lineCap="round";c.lineJoin="round";c.beginPath();c.moveTo(s.points[0].x,s.points[0].y);for(const p of s.points.slice(1))c.lineTo(p.x,p.y);if(s.points.length===1){c.arc(s.points[0].x,s.points[0].y,s.width/2,0,Math.PI*2);c.fill()}else c.stroke();c.globalAlpha=originalAlpha}
function clearDetail(){clearTimeout(detailTimer);detailAbort?.abort();detailAbort=null;detail=null;detailKey=""}
function requestDetail(){
 if((!ets&&(!bmpFile||!bmpHeader)&&(!tiffFile||!tiffHeader))||!source||!preview||zoom<=Math.min(preview.width/source.width,preview.height/source.height)*1.15){if(detailKey)clearDetail();return}
 const x=clamp(Math.floor(-ox/zoom),0,source.width),y=clamp(Math.floor(-oy/zoom),0,source.height);
 const right=clamp(Math.ceil((cssW-ox)/zoom),0,source.width),bottom=clamp(Math.ceil((cssH-oy)/zoom),0,source.height);
 const w=right-x,h=bottom-y;if(w<1||h<1)return;
 const key=[source.fingerprint,x,y,w,h].join(":");if(key===detailKey)return;
 clearDetail();detailKey=key;const controller=new AbortController();detailAbort=controller;const f=bmpFile,header=bmpHeader,activeEts=ets,tf=tiffFile,th=tiffHeader;
 detailTimer=setTimeout(async()=>{try{const r=activeEts?await decodeEtsRegion(activeEts,{x,y,width:w,height:h},1600,1600,controller.signal):tf?await decodeTiffRegion(tf,th,{x,y,width:w,height:h},1600,1600,controller.signal):await decodeBmpRegion(f,header,{x,y,width:w,height:h},1600,1600,controller.signal);
 if(!r||controller.signal.aborted||detailKey!==key)return;let c=r.canvas;if(!c){c=document.createElement("canvas");c.width=r.imageData.width;c.height=r.imageData.height;c.getContext("2d").putImageData(r.imageData,0,0)}detail={...r,canvas:c};draw()
 }catch(e){if(e.name!=="AbortError"&&detailKey===key)status("詳細表示失敗: "+e.message)}},120)
}
function readQuality(){return normalizeQuality(Object.fromEntries(Object.keys(QUALITY_DEFAULTS).map(k=>[k,Number($(k).value)])))}
function updateQualityLabels(){for(const k of Object.keys(QUALITY_DEFAULTS))$(k+"Value").textContent=$(k).value}
function setQuality(q){quality=normalizeQuality(q);for(const k of Object.keys(quality))$(k).value=String(quality[k]);updateQualityLabels();qualityCache=new WeakMap()}
function adjustedImage(raw){
 if(!raw||Object.values(quality).every(x=>!x))return raw;
 const key=JSON.stringify(quality),cached=qualityCache.get(raw);if(cached?.key===key)return cached.canvas;
 const c=document.createElement("canvas");c.width=raw.width;c.height=raw.height;const g=c.getContext("2d",{willReadFrequently:true});g.drawImage(raw,0,0);
 const im=g.getImageData(0,0,c.width,c.height);adjustPixels(im.data,c.width,c.height,quality);g.putImageData(im,0,0);qualityCache.set(raw,{key,canvas:c});return c;
}
function updateSuggestions(){
 const box=$("colorSuggestions");box.replaceChildren();
 if(!preview){$("suggestionHint").textContent="画像を開くと候補を表示します";return}
 try{
  const raw=adjustedImage(preview),c=document.createElement("canvas"),scale=Math.min(1,128/raw.width,128/raw.height);c.width=Math.max(1,Math.round(raw.width*scale));c.height=Math.max(1,Math.round(raw.height*scale));const g=c.getContext("2d",{willReadFrequently:true});g.drawImage(raw,0,0,c.width,c.height);
  const colors=recommendColors(g.getImageData(0,0,c.width,c.height).data);
  $("suggestionHint").textContent=colors.length?"全体画像から評価（不透明度100%基準）":"評価できる画素がありません";
  for(const [i,c] of colors.entries()){const b=document.createElement("button");b.type="button";b.className="suggestion";b.title=c.hex+"：クリックで次の線色に設定";const sw=document.createElement("span");sw.className="swatch";sw.style.backgroundColor=c.hex;b.append(sw,document.createTextNode((i===0?"推奨 ":"")+c.name));b.onclick=()=>{$("color").value=c.hex;storePreferences();draw();autosave()};box.append(b)}
 }catch(e){$("suggestionHint").textContent="色候補の評価に失敗しました："+e.message}
}
function applyQualityInput(){clearTimeout(qualityTimer);setQuality(readQuality());storePreferences();draw();updateSuggestions();autosave()}
function scheduleQuality(){updateQualityLabels();clearTimeout(qualityTimer);qualityTimer=setTimeout(applyQualityInput,120)}
function render(){frame=0;ctx.setTransform(dpr,0,0,dpr,0,0);ctx.clearRect(0,0,cssW,cssH);if(!source||!preview)return;ctx.save();ctx.translate(ox,oy);ctx.scale(zoom,zoom);ctx.beginPath();ctx.rect(0,0,source.width,source.height);ctx.clip();ctx.globalAlpha=+$("opacity").value/100;ctx.imageSmoothingEnabled=zoom<1;ctx.drawImage(adjustedImage(preview),0,0,source.width,source.height);if(detail){ctx.clearRect(detail.x,detail.y,detail.width,detail.height);ctx.drawImage(adjustedImage(detail.canvas),detail.x,detail.y,detail.width,detail.height);}ctx.globalAlpha=+$("alpha").value/100;if($("show").checked&&!overlayPeekHidden){for(const s of strokes)path(ctx,s);if(tool==="select"&&strokes[selectedStroke])drawSelection(ctx,strokes[selectedStroke]);if(draft){path(ctx,draft);if(tool==="poly"&&cursor){ctx.setLineDash([5/zoom,4/zoom]);path(ctx,{...draft,points:[draft.points.at(-1),snap(world(cursor))]});ctx.setLineDash([])}}}drawMeasurement(ctx);drawPlan(ctx);drawScalePick(ctx);ctx.restore();$("info").textContent=source.width.toLocaleString()+" × "+source.height.toLocaleString()+" px ｜ "+Math.round(zoom*100)+"% ｜ "+strokes.length+" 本"+(overlayPeekHidden?" ｜ 粒界一時非表示（H）":"")+(detail?(ets?" ｜ ETS L"+detail.level:tiffFile?" ｜ TIFF詳細表示":" ｜ BMP詳細表示"):"");requestDetail()}
function draw(){if(!frame)frame=requestAnimationFrame(render)}
function controls(){updateActiveToolLabel();if(loading){overlayPeekHidden=false;selectedStroke=-1;}updateStrokeEditControls();for(const id of ["image","vsiFolder","etsFile","project","localFolder"])$(id).disabled=loading;$("vsiChoice").disabled=loading||!vsiChoices.length;$("openVsi").disabled=loading||!vsiChoices.length||$("vsiChoice").value==="";for(const id of ["save","svg","png","mask","fit","actual"])$(id).disabled=!source||loading;$("undo").disabled=!undo.length||loading;$("redo").disabled=!redo.length||loading;$("finish").disabled=!draft||draft.points.length<2||tool!=="poly"||loading;updateMeasurement();draw()}
function fit(){if(!source)return;zoom=Math.min(cssW/source.width,cssH/source.height)*.96;ox=(cssW-source.width*zoom)/2;oy=(cssH-source.height*zoom)/2;draw()}
function resize(){const r=canvas.getBoundingClientRect(),oldW=cssW,oldH=cssH;cssW=Math.max(1,r.width);cssH=Math.max(1,r.height);dpr=Math.min(devicePixelRatio||1,2);canvas.width=Math.round(cssW*dpr);canvas.height=Math.round(cssH*dpr);ox+=(cssW-oldW)/2;oy+=(cssH-oldH)/2;draw()}
new ResizeObserver(resize).observe(canvas);
function updateOpacityLabels(){for(const id of ["strokeAlpha","opacity","alpha"])$(id+"Value").textContent=$(id).value+"%"}
function saveStatus(message){$("saveState").textContent=message}
function preferences(){return {...style(),tool,snap:$("snap").checked,show:$("show").checked,imageOpacity:Number($("opacity").value),layerOpacity:Number($("alpha").value),quality:readQuality()}}
function storePreferences(){try{localStorage.setItem(PREF_KEY,JSON.stringify(preferences()));hasPreferences=true;$("prefsState").textContent="設定保存済み"}catch(e){$("prefsState").textContent="設定保存不可（ブラウザ制限）"}}
function applyPreferences(s,{brush=true,view=true,imageQuality=true}={}){
 if(!s||typeof s!=="object")return;
 if(brush){
  if(typeof s.color==="string"&&/^#[0-9a-f]{6}$/i.test(s.color))$("color").value=s.color;
  if(Number.isFinite(s.width))$("width").value=String(clamp(s.width,1,100));
  if(Number.isFinite(s.opacity))$("strokeAlpha").value=String(Math.round(clamp(s.opacity,0,1)*100));
  if(typeof s.snap==="boolean")$("snap").checked=s.snap;
  if(["free","poly","line","erase","pan","select"].includes(s.tool))setTool(s.tool,false);
 }
 if(view){
  if(Number.isFinite(s.imageOpacity))$("opacity").value=String(clamp(s.imageOpacity,0,100));
  if(Number.isFinite(s.layerOpacity))$("alpha").value=String(clamp(s.layerOpacity,0,100));
  if(typeof s.show==="boolean")$("show").checked=s.show;
 }
 if(imageQuality&&s.quality&&typeof s.quality==="object")setQuality(s.quality);
 updateOpacityLabels();
}
function restorePreferences(){try{const s=JSON.parse(localStorage.getItem(PREF_KEY)||"null");if(s&&typeof s==="object"){applyPreferences(s);hasPreferences=true;$("prefsState").textContent="前回の設定を復元"}}catch(e){$("prefsState").textContent="設定の復元不可"}}
function snapshot(){return {format:"graintracer-manual",formatVersion:1,source:{...source},strokes,planimetric:{...plan,marks:plan.marks.slice()},measurement:{calibration,visible:measureVisible,mergeTolerance,overrides:measureOverrides.slice()},settings:preferences(),view:{zoom,centerX:(cssW/2-ox)/zoom,centerY:(cssH/2-oy)/zoom},savedAt:new Date().toISOString()}}
function queueSave(p,revision){
 const work=saveChain.then(()=>saveAutosave(p.source.fingerprint,p));
 saveChain=work.catch(()=>{});
 return work.then(()=>{if(source?.fingerprint===p.source.fingerprint&&revision===saveRevision)saveStatus("自動保存済み "+new Date(p.savedAt).toLocaleTimeString("ja-JP"))},e=>{if(source?.fingerprint===p.source.fingerprint&&revision===saveRevision)saveStatus("自動保存失敗：JSONで保存してください ("+e.message+")")});
}
function autosave(){clearTimeout(timer);if(!source||loading)return;const revision=++saveRevision;saveStatus("自動保存待ち…");timer=setTimeout(()=>{if(source&&!loading&&revision===saveRevision)queueSave(snapshot(),revision)},400)}
async function flush(){clearTimeout(timer);clearTimeout(qualityTimer);setQuality(readQuality());if(source){const revision=++saveRevision;saveStatus("自動保存中…");await queueSave(snapshot(),revision)}}
function applyWorkspace(p,{automatic=false}={}){
 // Latest browser-wide brush settings win on automatic image reload.
 // Explicit JSON restore restores its own settings instead.
 applyPreferences(p.settings,{brush:!automatic||!hasPreferences,view:!automatic||!hasPreferences,imageQuality:true});
 const v=p.view;
 if(v&&[v.zoom,v.centerX,v.centerY].every(Number.isFinite)&&v.zoom>0&&v.zoom<=32){
  zoom=clamp(v.zoom,Math.min(.01,zoom),32);ox=cssW/2-v.centerX*zoom;oy=cssH/2-v.centerY*zoom;
 }
 restoreMeasurement(p);updateOpacityLabels();draw();
}

function resetSaveState(){++saveRevision;saveStatus("新規作業：未保存")}
// History states share immutable committed stroke arrays and polyline point arrays.
const HISTORY_LIMIT=500;
function historyState(){return {strokes,draft:tool==="poly"?draft:null}}
function remember(){undo.push(historyState());if(undo.length>HISTORY_LIMIT)undo.shift();redo=[]}
function discardPolyline(){if(tool==="poly"&&draft){while(undo.length&&undo.at(-1).strokes===strokes)undo.pop();redo=[]}draft=null}
function change(next){discardPolyline();selectedStroke=-1;remember();strokes=next;resetCorrections();autosave();controls()}
function addPolylineVertex(q){remember();draft=draft?{...draft,points:[...draft.points,q]}:{...style(),points:[q]};controls()}
function finish(){if(draft?.points.length>1){const s=draft;draft=null;if(tool==="poly"){strokes=[...strokes,s];redo=[];selectedStroke=-1;resetCorrections();autosave();controls()}else change([...strokes,s])}else{discardPolyline();controls()}}
function cancel(){stopPlanMode();stopScalePick();discardPolyline();drag=null;selectedStroke=-1;controls()}
function updateActiveToolLabel(){$("activeToolLabel").textContent="ツール："+({free:"ペン",poly:"折れ線",line:"直線",erase:"線を削除",pan:"移動",select:"線を選択"}[tool]||tool)}
function activateTool(t){tool=t;if(t==="select")$("editWidth").value=String(style().width);for(const b of document.querySelectorAll("[data-tool]"))b.classList.toggle("active",b.dataset.tool===t);canvas.style.cursor=t==="pan"?"grab":t==="select"?"default":"crosshair"}
function setTool(t,persist=true){if(t===tool&&!planMode)return;cancel();activateTool(t);controls();if(persist){storePreferences();autosave()}}
function restoreHistory(s){const changed=strokes!==s.strokes;strokes=s.strokes;draft=s.draft;if(draft)activateTool("poly");if(changed)resetCorrections();autosave();controls()}
function navigateHistory(from,to){if(loading||planBusy||!from.length)return;stopPlanMode();stopScalePick();if(drag){if(drag.kind!=="pan")draft=null;drag=null}selectedStroke=-1;to.push(historyState());restoreHistory(from.pop())}
function back(){navigateHistory(undo,redo)}
function forward(){navigateHistory(redo,undo)}
function segmentDistance(p,a,b){const dx=b.x-a.x,dy=b.y-a.y,t=clamp(((p.x-a.x)*dx+(p.y-a.y)*dy)/(dx*dx+dy*dy||1),0,1);return Math.hypot(p.x-a.x-t*dx,p.y-a.y-t*dy)}
function updateStrokeEditControls(){
 const selected=strokes[selectedStroke];
 $("editWidth").disabled=loading||!source||!strokes.length;
 $("applyWidthSelected").disabled=loading||!source||!selected;
 $("applyWidthAll").disabled=loading||!source||!strokes.length;
 $("strokeSelection").textContent=selected?"選択中：線 "+(selectedStroke+1)+" / "+strokes.length+"（"+selected.width+" px）":"選択なし";
}
function drawSelection(c,s){
 // Screen-space dashed halo, never written to JSON or exported.
 c.save();c.globalAlpha=1;c.strokeStyle="#00e5ff";c.lineWidth=s.width+5/zoom;c.lineCap="round";c.lineJoin="round";c.setLineDash([6/zoom,5/zoom]);c.beginPath();c.moveTo(s.points[0].x,s.points[0].y);for(const p of s.points.slice(1))c.lineTo(p.x,p.y);c.stroke();c.restore();
 // Restore the selected line above its halo.
 path(c,s);
}
function hitStroke(p){
 let best=-1,closest=Infinity;
 for(let i=strokes.length-1;i>=0;i--){
  const s=strokes[i];let d=Infinity;
  for(let j=0;j<s.points.length;j++)d=Math.min(d,segmentDistance(p,s.points[j],s.points[Math.max(0,j-1)]));
  if(d<=s.width/2+8/zoom&&d<closest){closest=d;best=i}
 }
 return best;
}
function selectStroke(p){
 selectedStroke=hitStroke(p);
 if(selectedStroke>=0)$("editWidth").value=String(strokes[selectedStroke].width);
 controls();
}
function applyExistingWidth(all){
 if(loading||!source||!strokes.length||(!all&&!strokes[selectedStroke]))return;
 const raw=Number($("editWidth").value);
 if(!Number.isFinite(raw)||raw<1||raw>100){status("既存線の太さは1～100 pxで指定してください");return}
 const selected=selectedStroke,next=strokes.map((s,i)=>(all||i===selected)&&s.width!==raw?{...s,width:raw}:s);
 if(next.every((s,i)=>s===strokes[i])){status("線幅はすでに "+raw+" px です");return}
 change(next);
 if(tool==="select"&&selected>=0){selectedStroke=selected;controls()}
 status((all?"全 "+next.length+" 本":"選択した線")+"の太さを "+raw+" px に変更しました");
}
function erase(p){for(let i=strokes.length-1;i>=0;i--){const s=strokes[i];for(let j=0;j<s.points.length;j++){if(segmentDistance(p,s.points[j],s.points[Math.max(0,j-1)])<=8/zoom+s.width/2){change(strokes.filter((_,k)=>k!==i));return}}}}
canvas.addEventListener("pointerdown",e=>{if(!source||loading||planBusy||drag||![0,1].includes(e.button))return;e.preventDefault();const p=point(e);cursor=p;if(e.button===1||(tool==="pan"&&!scalePicking&&!planMode)){drag={id:e.pointerId,kind:"pan",p,ox,oy};canvas.setPointerCapture(e.pointerId);return}if(!inside(p)){if(tool==="select"){selectedStroke=-1;controls()}return}const q=world(p);if(planMode){planClick(q);return}if(scalePicking){if(scalePoints.length===2)scalePoints=[];scalePoints.push(q);controls();return}if(tool==="select"){selectStroke(q);return}if(tool==="erase"){erase(q);return}if(tool==="poly"){if(e.detail>1)return;addPolylineVertex(snap(q));return}draft={...style(),points:[snap(q)]};drag={id:e.pointerId,kind:tool};canvas.setPointerCapture(e.pointerId);draw()});
canvas.addEventListener("pointermove",e=>{if(!source||loading)return;const p=point(e);cursor=p;if(drag&&drag.id===e.pointerId){if(drag.kind==="pan"){ox=drag.ox+p.x-drag.p.x;oy=drag.oy+p.y-drag.p.y}else if(draft){const q=world(p);if(drag.kind==="line")draft.points=[draft.points[0],snap(q)];else if(dist(q,draft.points.at(-1))>=Math.max(.25,.7/zoom))draft.points.push(q)}}draw()});
canvas.addEventListener("pointerup",e=>{if(!drag||drag.id!==e.pointerId)return;const kind=drag.kind;drag=null;if(kind==="pan")autosave();if(kind!=="pan"&&draft){const q=snap(world(point(e)));if(kind==="line")draft.points=[draft.points[0],q];else if(dist(q,draft.points.at(-1))>0)draft.points.push(q);finish()}draw()});
canvas.addEventListener("pointercancel",cancel);canvas.addEventListener("dblclick",e=>{if(tool==="poly"&&!scalePicking&&!planMode){e.preventDefault();if(draft?.points.length>1)finish()}});canvas.addEventListener("auxclick",e=>e.preventDefault());canvas.addEventListener("contextmenu",e=>{e.preventDefault();if(source&&!loading&&!drag&&tool==="poly"&&!scalePicking&&!planMode&&draft?.points.length>1)finish()});
canvas.addEventListener("wheel",e=>{if(!source||loading)return;e.preventDefault();const p=point(e),next=clamp(zoom*Math.exp(-e.deltaY*.0015),Math.min(.01,zoom),32),ratio=next/zoom;ox=p.x-(p.x-ox)*ratio;oy=p.y-(p.y-oy)*ratio;zoom=next;draw();autosave()},{passive:false});
for(const b of document.querySelectorAll("[data-tool]"))b.onclick=()=>setTool(b.dataset.tool);
$("applyWidthSelected").onclick=()=>applyExistingWidth(false);$("applyWidthAll").onclick=()=>applyExistingWidth(true);
$("finish").onclick=finish;$("undo").onclick=back;$("redo").onclick=forward;$("fit").onclick=()=>{fit();autosave()};$("actual").onclick=()=>{if(source){const q=world({x:cssW/2,y:cssH/2});zoom=1;ox=cssW/2-q.x;oy=cssH/2-q.y;draw();autosave()}};
for(const id of ["show","opacity","alpha","snap","strokeAlpha","color","width"])$(id).oninput=()=>{updateOpacityLabels();storePreferences();draw();autosave()};
for(const k of Object.keys(QUALITY_DEFAULTS)){$(k).oninput=scheduleQuality;$(k).onchange=applyQualityInput}
$("resetQuality").onclick=()=>{clearTimeout(qualityTimer);setQuality(QUALITY_DEFAULTS);storePreferences();draw();updateSuggestions();autosave()};
$("suggestColors").onclick=()=>{clearTimeout(qualityTimer);setQuality(readQuality());storePreferences();draw();updateSuggestions();autosave()};
function saveRibbon(){try{localStorage.setItem(RIBBON_KEY,JSON.stringify({tab:ribbonTab,collapsed:ribbonCollapsed}))}catch{}}
function updateRibbon(persist=true){
 for(const id of RIBBON_TABS){const active=id===ribbonTab,b=$("tab-"+id);b.setAttribute("aria-selected",String(active));b.tabIndex=active?0:-1;$("panel-"+id).hidden=!active}
 $("ribbonPanels").hidden=ribbonCollapsed;
 $("toggleRibbon").setAttribute("aria-expanded",String(!ribbonCollapsed));
 $("toggleRibbon").textContent=ribbonCollapsed?"リボンを展開 ▾":"リボンを折りたたむ ▴";
 if(persist)saveRibbon();
}
function selectRibbon(id,{focus=false}={}){
 if(!RIBBON_TABS.includes(id))return;
 if(id!=="plan")stopPlanMode();
 const cancelScale=id!=="scale"&&scalePicking;
 if(cancelScale)stopScalePick();
 ribbonTab=id;ribbonCollapsed=false;updateRibbon();
 if(cancelScale){controls();status("スケールバーの点指定を取消しました（適用済みの校正値は維持）")}else{updatePlan();draw()}
 if(focus)$("tab-"+id).focus();
}
function toggleRibbon(){ribbonCollapsed=!ribbonCollapsed;updateRibbon()}
function initRibbon(){
 try{const s=JSON.parse(localStorage.getItem(RIBBON_KEY)||"null");if(RIBBON_TABS.includes(s?.tab))ribbonTab=s.tab;if(typeof s?.collapsed==="boolean")ribbonCollapsed=s.collapsed}catch{}
 for(const id of RIBBON_TABS){
  const b=$("tab-"+id);b.onclick=()=>selectRibbon(id);
  b.ondblclick=()=>{ribbonCollapsed=true;updateRibbon()};
  b.onkeydown=e=>{const i=RIBBON_TABS.indexOf(id);const next=e.key==="ArrowRight"?RIBBON_TABS[(i+1)%RIBBON_TABS.length]:e.key==="ArrowLeft"?RIBBON_TABS[(i+RIBBON_TABS.length-1)%RIBBON_TABS.length]:e.key==="Home"?RIBBON_TABS[0]:e.key==="End"?RIBBON_TABS.at(-1):null;if(next){e.preventDefault();e.stopPropagation();selectRibbon(next,{focus:true})}}
 }
 $("toggleRibbon").onclick=toggleRibbon;for(const id of ["measureOpenScale","planOpenScale"])$(id).onclick=()=>selectRibbon("scale",{focus:true});updateRibbon(false);
}
function setOverlayPeekHidden(hidden){if(overlayPeekHidden===hidden)return;overlayPeekHidden=hidden;draw()}
window.addEventListener("keydown",e=>{
 const k=e.key.toLowerCase();
 if((e.ctrlKey||e.metaKey)&&k==="f1"){e.preventDefault();if(!e.repeat)toggleRibbon();return}
 const editing=e.target?.closest?.("input,textarea,select,[contenteditable]:not([contenteditable=false])");
 if(!loading&&(e.ctrlKey||e.metaKey)&&k==="s"&&source){e.preventDefault();saveProjectFile();return}
 if(editing||loading)return;
 if(e.ctrlKey||e.metaKey){if(k==="z"||k==="y"){e.preventDefault();(k==="y"||e.shiftKey?forward:back)()}return}
 if(e.altKey)return;
 if(k==="h"){if(source){e.preventDefault();setOverlayPeekHidden(true)}return}
 if(k==="escape")cancel();
 if(k==="enter"&&tool==="poly"&&!scalePicking&&!planMode){e.preventDefault();if(draft?.points.length>1)finish()}
 const t={b:"free",p:"poly",l:"line",e:"erase",m:"pan",s:"select"}[k];if(t)setTool(t)
});
window.addEventListener("keyup",e=>{if(e.key.toLowerCase()==="h")setOverlayPeekHidden(false)});
window.addEventListener("blur",()=>setOverlayPeekHidden(false));
document.addEventListener("visibilitychange",()=>{if(document.hidden){setOverlayPeekHidden(false);clearTimeout(qualityTimer);setQuality(readQuality());storePreferences();if(source&&!loading)void flush()}});

function validate(p){if(p?.format!=="graintracer-manual"||p.formatVersion!==1||!Array.isArray(p.strokes))throw Error("未対応のJSON形式です");if(!source||p.source?.fingerprint!==source.fingerprint||p.source.width!==source.width||p.source.height!==source.height)throw Error("先に同じ元画像を開いてください");return p.strokes.map(s=>{if(!/^#[0-9a-f]{6}$/i.test(s.color)||!Number.isFinite(s.width)||s.width<1||s.width>100||!Array.isArray(s.points)||s.points.length<2||s.points.some(q=>!Number.isFinite(q.x)||!Number.isFinite(q.y)||q.x<0||q.y<0||q.x>source.width||q.y>source.height))throw Error("不正な描画データ");return {color:s.color,width:s.width,opacity:strokeOpacity(s),points:s.points.map(q=>({x:q.x,y:q.y}))}})}
$("image").onchange=async e=>{const f=e.target.files[0];e.target.value="";if(!f||loading)return;loading=true;controls();const token=++generation;try{await flush();cancel();status("画像読み込み中…");let h,pc=document.createElement("canvas"),isTiff=/\.tiff?$/i.test(f.name)||f.type==="image/tiff";if(isTiff){h=await parseTiff(f);const p=await decodeTiffRegion(f,h,{x:0,y:0,width:h.width,height:h.height},2400,2400,undefined,n=>status("TIFF読み込み "+Math.round(n*100)+"%"));pc.width=p.imageData.width;pc.height=p.imageData.height;pc.getContext("2d").putImageData(p.imageData,0,0)}else if(/\.bmp$/i.test(f.name)||f.type==="image/bmp"){h=await parseBmpHeader(f);const p=await decodeBmpPreview(f,h,{maxWidth:2400,maxHeight:2400,onProgress:n=>status("BMP読み込み "+Math.round(n*100)+"%")});pc.width=p.width;pc.height=p.height;pc.getContext("2d").putImageData(p.imageData,0,0)}else{const im=await createImageBitmap(f);try{h={width:im.width,height:im.height,bitDepth:0};const p=computePreviewSize(h.width,h.height,2400,2400);pc.width=p.width;pc.height=p.height;pc.getContext("2d").drawImage(im,0,0,p.width,p.height)}finally{im.close()}}const fingerprint=await fingerprintSource(f,h);if(token!==generation)return;clearDetail();closeEts(ets);ets=null;originalImageFile=f;tiffFile=isTiff?f:null;tiffHeader=isTiff?h:null;autoCalibration=h.autoCalibration??null;bmpFile=h.rowStride?f:null;bmpHeader=h.rowStride?h:null;source={name:f.name,size:f.size,width:h.width,height:h.height,bitDepth:h.bitDepth,fingerprint};preview=pc;strokes=[];undo=[];redo=[];resetMeasurement();selectedStroke=-1;resetSaveState();$("empty").hidden=true;fit();let restored=false;try{const p=await loadAutosave(fingerprint);if(p){strokes=validate(p);applyWorkspace(p,{automatic:true});restored=true;saveStatus("自動保存から復元"+(p.savedAt?" "+new Date(p.savedAt).toLocaleString("ja-JP"):""))}}catch(e){status("自動保存読込失敗: "+e.message)}updateSuggestions();status((restored?"自動保存から復元: ":"読込完了: ")+f.name+"（表示解像度 "+pc.width+"×"+pc.height+"） ｜ "+(calibration?"校正: "+calibration.label:"校正未取得"))}catch(err){status("読込失敗: "+err.message)}finally{loading=false;controls()}};
async function openVsi(choice){
 if(!choice||loading)return;loading=true;controls();let candidate=null;try{
  await flush();cancel();status("VSI/ETSヘッダーを解析中…");
  const meta=await readVsiMeta(choice.vsi,choice.stack);
  candidate=await parseEts(choice.file,meta);
  const p=await decodeEtsRegion(candidate,{x:0,y:0,width:candidate.width,height:candidate.height},2400,2400,undefined,n=>status("ETSプレビュー "+Math.round(n*100)+"%"));
  if(!p)throw Error("ETSプレビューを作成できません");
  const ef=await fingerprintSource(choice.file,candidate),vf=choice.vsi?await fingerprintSource(choice.vsi,candidate):"standalone";
  const fingerprint="ets:"+ef+":"+vf;
  clearDetail();closeEts(ets);ets=candidate;candidate=null;originalImageFile=null;bmpFile=null;bmpHeader=null;tiffFile=null;tiffHeader=null;autoCalibration=ets.sizeSource!=="tile-grid"&&(!meta.width||meta.width===ets.width)&&(!meta.height||meta.height===ets.height)&&validCalibration(meta.calibration)?meta.calibration:null;
  source={vsiName:choice.vsi?.name??null,name:choice.vsi?choice.vsi.name.replace(/\.vsi$/i,"")+"_stack"+choice.stack+"_"+choice.file.name:choice.file.name,size:choice.file.size,width:ets.width,height:ets.height,bitDepth:ets.bitDepth,fingerprint,format:"vsi-ets",sizeSource:ets.sizeSource,originKnown:ets.originKnown,stack:choice.stack};
  preview=p.canvas;strokes=[];undo=[];redo=[];resetMeasurement();selectedStroke=-1;resetSaveState();$("empty").hidden=true;fit();
  let restored=false;try{const saved=await loadAutosave(fingerprint);if(saved){strokes=validate(saved);applyWorkspace(saved,{automatic:true});restored=true;saveStatus("自動保存から復元"+(saved.savedAt?" "+new Date(saved.savedAt).toLocaleString("ja-JP"):""))}}catch(e){status("自動保存読込失敗: "+e.message)}
  updateSuggestions();status((restored?"自動保存から復元: ":"ETS読込完了: ")+choice.label+" ｜ "+["非圧縮","","JPEG","JPEG 2000"][ets.compression]+" ｜ "+(ets.sizeSource==="tile-grid"?"寸法はタイル範囲（推定）":"画像寸法取得済み")+(ets.originKnown?"":"・原点未検証")+" ｜ "+(calibration?"校正: "+calibration.label:"校正未取得"));
 }catch(e){closeEts(candidate);status("VSI読込失敗: "+e.message)}finally{loading=false;controls()}
}
function setVsiChoices(choices,summary){
 vsiChoices=choices;const select=$("vsiChoice");select.replaceChildren(new Option("VSI/ETS画像を選択",""));
 choices.forEach((c,i)=>select.add(new Option(c.label+" ("+(c.file.size/1048576).toFixed(1)+" MiB)",String(i))));
 $("detected").textContent=summary;
 if(choices.length){select.value="0";controls();status(summary+" ｜ 先頭の画像を開きます");return openVsi(choices[0])}
 controls();status(summary+" ｜ 対応する画像が見つかりません。VSIとETSを含む親フォルダを選択してください。");
}
const folderPaths=new WeakMap();
const relativePath=f=>folderPaths.get(f)||f.webkitRelativePath||f.name;
async function loadVsiFiles(files){
 if(loading)return;
 try{
  const etsFiles=files.filter(f=>/\.ets$/i.test(f.name)),vsiFiles=files.filter(f=>/\.vsi$/i.test(f.name));
  const summary="検出: VSI "+vsiFiles.length+" 件 / ETS "+etsFiles.length+" 件";
  status(summary+" ｜ 関連付け中…");
  const sets=discoverVsi(files,relativePath);
  const choices=sets.flatMap(v=>v.stacks.map(s=>({...s,vsi:v.file,label:v.file.name+" / stack"+s.stack+" / "+s.file.name})));
  const paired=new Set(choices.map(c=>c.file));
  for(const file of etsFiles)if(!paired.has(file))choices.push({file,label:"[未関連付け・ETS単体] "+relativePath(file),stack:null});
  await setVsiChoices(choices,summary+" / 関連付け "+paired.size+" 件"+(etsFiles.length>paired.size?" / 未関連付け "+(etsFiles.length-paired.size)+" 件":""));
 }catch(err){status("フォルダ解析失敗: "+(err.message||String(err)))}
}
$("vsiFolder").onchange=e=>{const files=Array.from(e.target.files||[]);e.target.value="";if(files.length)void loadVsiFiles(files)};
async function collectDirectory(handle,prefix,files){
 for await(const child of handle.values()){
  const path=prefix+"/"+child.name;
  if(child.kind==="directory")await collectDirectory(child,path,files);
  else if(/\.(vsi|ets)$/i.test(child.name)){const f=await child.getFile();folderPaths.set(f,path);files.push(f)}
 }
}
async function collectEntry(entry,files){
 if(entry.isFile){if(/\.(vsi|ets)$/i.test(entry.name)){const f=await new Promise((res,rej)=>entry.file(res,rej));folderPaths.set(f,entry.fullPath.replace(/^\//,""));files.push(f)}return}
 if(!entry.isDirectory)return;
 const reader=entry.createReader();for(;;){const items=await new Promise((res,rej)=>reader.readEntries(res,rej));if(!items.length)break;for(const item of items)await collectEntry(item,files)}
}
async function readLocalFolder(collect){
 if(loading)return;loading=true;controls();const files=[];
 try{await collect(files)}catch(e){loading=false;controls();if(e.name!=="AbortError")status("フォルダ読込失敗: "+e.message+" ｜ 従来方式も利用できます");return}
 loading=false;controls();if(!files.length){status("VSI/ETSが見つかりません");return}await loadVsiFiles(files);
}
$("localFolder").onclick=()=>{
 if(loading)return;
 if(typeof window.showDirectoryPicker!=="function"){$("vsiFolder").click();return}
 void readLocalFolder(async files=>{const handle=await window.showDirectoryPicker({mode:"read",id:"graintracer-vsi"});status("ローカルフォルダを検索中…");await collectDirectory(handle,handle.name,files)});
};
const dropTarget=document.querySelector("main");
dropTarget.addEventListener("dragover",e=>{if(Array.from(e.dataTransfer?.types||[]).includes("Files")){e.preventDefault();e.dataTransfer.dropEffect="copy"}});
dropTarget.addEventListener("drop",e=>{e.preventDefault();if(loading)return;const entries=Array.from(e.dataTransfer?.items||[]).filter(i=>i.kind==="file").map(i=>i.webkitGetAsEntry?.()).filter(Boolean);if(!entries.length){status("フォルダのドラッグ＆ドロップは非対応です。フォルダ選択をご利用ください");return}void readLocalFolder(async files=>{status("ドロップされたフォルダを検索中…");for(const entry of entries)await collectEntry(entry,files)})});
$("etsFile").onchange=async e=>{const file=e.target.files?.[0];e.target.value="";if(file&&!loading)await setVsiChoices([{file,label:file.name,stack:null}],"検出: ETS 1 件（単体）")};
$("vsiChoice").onchange=e=>{controls();if(e.target.value!=="")openVsi(vsiChoices[Number(e.target.value)])};
$("openVsi").onclick=()=>{const value=$("vsiChoice").value;if(value!=="")openVsi(vsiChoices[Number(value)])};
$("project").onchange=async e=>{const f=e.target.files[0];e.target.value="";if(!f||loading)return;try{const p=JSON.parse(await f.text()),restored=validate(p);cancel();change(restored);applyWorkspace(p);storePreferences();updateSuggestions();autosave();status("JSON復元完了")}catch(err){status(err.message)}};
function download(blob,suffix,name=source.name){const a=document.createElement("a"),url=URL.createObjectURL(blob);a.href=url;a.download=name.replace(/\.[^.]+$/,"")+suffix;document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),3000)}

const RESULT_MAX_SIDE=4096;
function resultAnnotationStyle(width,height){
 const scale=Math.max(1,Math.max(width,height)/1000);
 return {boundary:1.4*scale,line:2*scale,halo:3.6*scale,dash:[8*scale,4*scale],hitRadius:4*scale,markerRadius:5*scale,outline:1.3*scale,markerHalo:2.8*scale,font:13*scale,pad:4*scale,offset:8*scale};
}
function drawResultAnnotations(g,src,trace,mode,rows,marks,canvasWidth,canvasHeight){
 const sx=canvasWidth/src.width,sy=canvasHeight/src.height,z=Math.min(sx,sy);
 const a=resultAnnotationStyle(canvasWidth,canvasHeight);
 g.save();g.scale(sx,sy);g.globalAlpha=1;
 // Keep original coordinates and count data; adjust only the exported annotation styling.
 for(const s of trace)path(g,{...s,width:Math.max(s.width,a.boundary/z),opacity:Math.max(strokeOpacity(s),.85)});
 function marker(x,y,r,fill){
  g.beginPath();g.arc(x,y,r/z,0,Math.PI*2);
  g.strokeStyle="#151a21";g.lineWidth=a.markerHalo/z;g.stroke();
  g.fillStyle=fill;g.fill();g.strokeStyle="#ffffff";g.lineWidth=a.outline/z;g.stroke();
 }
 function label(text,x,y,color){
  g.font="600 "+a.font/z+"px sans-serif";g.textBaseline="top";
  const pad=a.pad/z,tw=g.measureText(text).width,th=a.font/z*1.35;
  x=Math.max(pad,Math.min(src.width-tw-pad*2,x));y=Math.max(pad,Math.min(src.height-th-pad*2,y));
  g.fillStyle="rgba(18,22,29,.88)";g.fillRect(x-pad,y-pad,tw+pad*2,th+pad*2);g.fillStyle=color;g.fillText(text,x,y);
 }
 if(mode==="intercept"){
  for(const l of rows){
   const color=l.vertical?"#42c5ff":"#ffdc48";
   g.setLineDash(a.dash.map(v=>v/z));g.beginPath();
   if(l.vertical){g.moveTo(l.position,0);g.lineTo(l.position,l.length)}else{g.moveTo(0,l.position);g.lineTo(l.length,l.position)}
   g.strokeStyle="rgba(15,20,27,.8)";g.lineWidth=a.halo/z;g.stroke();
   g.strokeStyle=color;g.lineWidth=a.line/z;g.stroke();
   g.setLineDash([]);
  }
  // Markers are drawn over all six lines so crossing measurement lines cannot obscure them.
  for(const l of rows)for(const q of l.hits)marker(l.vertical?l.position:q,l.vertical?q:l.position,a.hitRadius,"#ff4040");
  for(const l of rows)label(l.name+"  自動:"+l.count+" 採用:"+l.used,l.vertical?l.position+a.offset/z:a.offset/z,l.vertical?a.offset/z:l.position+a.offset/z,l.vertical?"#42c5ff":"#ffdc48");
 }else{
  for(const m of marks)marker(m.x,m.y,a.markerRadius,m.kind==="inside"?"#16b865":"#ffae30");
  label("緑：内部粒（1）　橙：端部粒（0.5）",a.offset/z,a.offset/z,"#ffffff");
 }
 if(mode==="intercept"&&rows.some(l=>l.used!==l.count))label("交点マーカーは自動検出位置。手動補正は数値のみ。",a.offset/z,src.height-(a.font*1.35+a.pad*2+a.offset)/z,"#ffffff");
 g.restore();
}
async function resultImage(src,trace,mode,rows,marks){
 const r={x:0,y:0,width:src.width,height:src.height};
 const sz=computePreviewSize(src.width,src.height,RESULT_MAX_SIDE,RESULT_MAX_SIDE);
 let raw;
 if(ets){const decoded=await decodeEtsRegion(ets,r,RESULT_MAX_SIDE,RESULT_MAX_SIDE,undefined,n=>status("測定画像作成 "+Math.round(n*100)+"%"));raw=decoded?.canvas}
 else if(bmpFile&&bmpHeader||tiffFile&&tiffHeader){
  const decoded=tiffFile?await decodeTiffRegion(tiffFile,tiffHeader,r,RESULT_MAX_SIDE,RESULT_MAX_SIDE,undefined,n=>status("測定画像作成 "+Math.round(n*100)+"%")):await decodeBmpRegion(bmpFile,bmpHeader,r,RESULT_MAX_SIDE,RESULT_MAX_SIDE);
  if(decoded){raw=document.createElement("canvas");raw.width=decoded.imageData.width;raw.height=decoded.imageData.height;raw.getContext("2d").putImageData(decoded.imageData,0,0)}
 }else if(originalImageFile){
  const im=await createImageBitmap(originalImageFile,{resizeWidth:sz.width,resizeHeight:sz.height,resizeQuality:"high"});
  try{raw=document.createElement("canvas");raw.width=im.width;raw.height=im.height;raw.getContext("2d").drawImage(im,0,0)}finally{im.close()}
 }
 if(!raw)throw Error("測定画像を読み出せません");
 if(source!==src)throw Error("元画像が変更されました");
 const c=document.createElement("canvas");c.width=raw.width;c.height=raw.height;const g=c.getContext("2d");
 g.fillStyle="#fff";g.fillRect(0,0,c.width,c.height);g.drawImage(adjustedImage(raw),0,0);
 drawResultAnnotations(g,src,trace,mode,rows,marks,c.width,c.height);
 const blob=await new Promise((resolve,reject)=>c.toBlob(b=>b?resolve(b):reject(Error("JPEGエンコード失敗")),"image/jpeg",.95));
 return {blob,width:c.width,height:c.height};
}
async function exportResults(mode){
 if(!source||loading||resultExportBusy||mode==="plan"&&(plan.stale||!plan.marks.length))return;
 if(!calibration&&!window.confirm("未校正です。px単位でCSVとJPGを出力しますか？ ASTM粒度番号参考値は算出されません。"))return;
 const src=source,trace=strokes,cal=calibration?{...calibration}:null,extra=mergeTolerance,rows=measurementRows(),marks=plan.marks.slice(),meta={...plan};
 resultExportBusy=true;loading=true;controls();status("測定結果のCSV・JPGを作成中…");
 try{
  const jpg=await resultImage(src,trace,mode,rows,marks);
  const data=mode==="intercept"?interceptCsvRows(rows,cal,extra,jpg):planCsvRows(src,marks,cal,meta,jpg);
  const filename=resultStem(src);
  download(new Blob([csvText(data)],{type:"text/csv;charset=utf-8"}),".csv",filename+".csv");
  download(jpg.blob,".jpg",filename+".jpg");
  status("CSV・JPGのダウンロードを開始しました。ブラウザの複数ファイル許可をご確認ください");
 }catch(e){status("測定結果出力失敗: "+e.message)}
 finally{resultExportBusy=false;loading=false;controls()}
}

function saveProjectFile(){if(!source||loading)return;clearTimeout(qualityTimer);setQuality(readQuality());storePreferences();download(new Blob([JSON.stringify(snapshot())],{type:"application/json"}),".manual.json");void flush();status("作業JSONのダウンロードを開始しました")}
$("save").onclick=saveProjectFile;
$("svg").onclick=()=>{const body=strokes.map(s=>'<polyline fill="none" stroke="'+s.color+'" stroke-width="'+s.width+'" stroke-opacity="'+strokeOpacity(s)+'" stroke-linecap="round" stroke-linejoin="round" points="'+s.points.map(p=>p.x+","+p.y).join(" ")+'"/>').join("\n");download(new Blob(['<svg xmlns="http://www.w3.org/2000/svg" width="'+source.width+'" height="'+source.height+'" viewBox="0 0 '+source.width+" "+source.height+'">'+body+"</svg>"],{type:"image/svg+xml"}),".boundaries.svg")};
function png(composite){const name=source.name;const c=document.createElement("canvas");c.width=preview.width;c.height=preview.height;const g=c.getContext("2d");if(composite)g.drawImage(preview,0,0);g.scale(c.width/source.width,c.height/source.height);for(const s of strokes)path(g,s);c.toBlob(b=>{if(b)download(b,composite?".preview.png":".boundaries.preview.png",name);else status("PNG出力失敗")},"image/png")}
$("png").onclick=()=>png(true);$("mask").onclick=()=>png(false);initRibbon();restorePreferences();updateOpacityLabels();updateQualityLabels();controls();window.grainTracerReady=true;status("準備完了：画像またはVSIフォルダを選択してください");
