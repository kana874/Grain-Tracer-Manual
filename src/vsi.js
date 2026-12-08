// ETS layout references: https://openreadout.github.io/openreadout/formats/vsi.html
// https://docs.aifo.dev/fastslide/formats/olympusvsi.html
const MAX_TABLE=64*1024*1024,MAX_CACHE=128*1024*1024;
const abort=signal=>{if(signal?.aborted)throw new DOMException("Aborted","AbortError")};
const fail=m=>{throw new Error(m)};
const read=async(f,o,n)=>{if(!Number.isSafeInteger(o)||!Number.isSafeInteger(n)||o<0||n<0||o+n>f.size)fail("ETS/VSIの範囲外データ");return new DataView(await f.slice(o,o+n).arrayBuffer())};
const u=(v,o)=>v.getUint32(o,true),i=(v,o)=>v.getInt32(o,true);
function offset(v,o){const n=Number(v.getBigUint64(o,true));if(!Number.isSafeInteger(n))fail("ファイルオフセットが大きすぎます");return n}
function magic(v,o,s){return [...s].every((c,k)=>v.getUint8(o+k)===c.charCodeAt(0))}
export function discoverVsi(files,pathFor=file=>file.webkitRelativePath||file.name){
 const a=[...files].map(file=>({file,path:pathFor(file).replaceAll("\\","/").normalize("NFC")}));
 return a.filter(x=>/\.vsi$/i.test(x.path)).map(v=>{
 const folder=v.path.replace(/[^/]+$/, "")+"_"+v.file.name.normalize("NFC").replace(/\.vsi$/i,"")+"_/";
 const stacks=a.filter(e=>e.path.toLowerCase().startsWith(folder.toLowerCase())&&/^stack\d+\/[^/]+\.ets$/i.test(e.path.slice(folder.length))).map(e=>({file:e.file,path:e.path,stack:Number(e.path.slice(folder.length).match(/^stack(\d+)/i)[1])})).sort((a,b)=>b.file.size-a.file.size);
 return {...v,stacks};
 });
}
export async function readVsiMeta(file,stack){
 if(!file||file.size<32)return {};
 const v=await read(file,0,Math.min(file.size,32*1024*1024));
 const nodes=[];let visited=0;
 function walk(base,end,parents,depth){
  if(depth>30||base+24>end||!magic(v,base,"\x18\x00IS"))return;
  const count=u(v,base+16);if(count>100000)return;
  let rel=u(v,base+8);const seen=new Set();
  for(let j=0;j<count&&rel;j++){
   if(seen.has(rel)||++visited>200000)return;seen.add(rel);
   const p=base+rel;if(p<base+24||p+16>end)return;
   const flags=u(v,p),tag=u(v,p+4),next=u(v,p+8),size=u(v,p+12),indexed=!!(flags&0x08000000),start=p+16+(indexed?4:0);
   if(start>end)return;const index=indexed?u(v,p+16):null;
   const chain=[...parents,{tag,index}];const limit=next?Math.min(end,base+next):end;
   if(flags&0x80000000){walk(start,limit,chain,depth+1)}
   else if(!(flags&0x40000000)&&size<=limit-start){nodes.push({tag,index,flags,start,size,parents})}
   rel=next;
  }
 }
 walk(8,v.byteLength,[],0);
 const candidates=nodes.filter(n=>n.parents.some(p=>p.tag===2001&&p.index===stack));
 const result={};
 function one(tag,len,kind){const matches=candidates.filter(n=>n.tag===tag&&n.size===len&&(kind===undefined||(n.flags&0xfff)===kind));if(!matches.length)return null;const values=matches.map(n=>Array.from(new Uint8Array(v.buffer,n.start,n.size)).join(","));return values.every(s=>s===values[0])?matches[0]:null}
 const rect=one(2053,16);if(rect){const w=i(v,rect.start+8),h=i(v,rect.start+12);if(w>0&&h>0){result.width=w;result.height=h}}
 const origin=one(2410,8);if(origin){result.originX=i(v,origin.start);result.originY=i(v,origin.start+4)}
 // Select only pixel size and unit belonging to this stack's settings.
 const settings=candidates.filter(n=>n.parents.at(-1)?.tag===2005);
 const sizes=settings.filter(n=>n.tag===2019&&n.size===16&&[0x104,0x10c,0x117].includes(n.flags&0xfff));
 const units=settings.filter(n=>n.tag===2020&&n.size>0&&n.size<=128);
 const factorFor=function physicalUnitFactor(unit){
 const s=String(unit??"").replace(/\0/g,"").trim().toLowerCase().replace(/μ/g,"µ").replace(/\s/g,"");
 return ({"µm":1,"um":1,"micrometer":1,"micrometre":1,"micron":1,"10^-6m^1":1,"10^-6m":1,"nm":.001,"10^-9m^1":.001,"mm":1000,"10^-3m^1":1000,"m":1e6,"10^0m^1":1e6})[s]??null;
};
 const factors=units.map(n=>{const raw=new Uint8Array(v.buffer,v.byteOffset+n.start,n.size);const kind=n.flags&0xfff;let unit="";if(kind===0xd||kind===0x200||raw.length>1&&raw[1]===0){unit=new TextDecoder("utf-16le").decode(raw)}else unit=new TextDecoder().decode(raw);return factorFor(unit)});
 const values=sizes.map(n=>[v.getFloat64(n.start,true),v.getFloat64(n.start+8,true)]);
 if(values.length&&factors.length&&factors[0]!==null&&factors.every(f=>f===factors[0])&&values.every(a=>a.every((x,j)=>Number.isFinite(x)&&x>0&&x===values[0][j]))){result.calibration={x:values[0][0]*factors[0],y:values[0][1]*factors[0],label:"VSIメタデータ (stack"+stack+")"}}

 return result;
}
export async function parseEts(file,meta={}){
 if(file.size<64)fail("ETSヘッダーが短すぎます");
 const sis=await read(file,0,64);if(!magic(sis,0,"SIS\x00")||u(sis,4)!==64)fail("未対応のSISヘッダー");
 const ndim=u(sis,12),eo=offset(sis,16),table=offset(sis,32),count=u(sis,40);
 if(ndim<3||ndim>8||!count)fail("未対応のETS次元/タイル数");
 const stride=20+4*ndim;if(count*stride>MAX_TABLE)fail("ETSタイルテーブルが上限を超えています");
 const eh=await read(file,eo,Math.min(232,file.size-eo));if(eh.byteLength<112||!magic(eh,0,"ETS\x00"))fail("ETSヘッダー不正");
 const type=u(eh,8),channels=u(eh,12),compression=u(eh,20),tw=u(eh,28),th=u(eh,32),depth=u(eh,36);
 if(type!==2||![1,3].includes(channels)||depth!==1||!tw||!th||tw*th>16*1024*1024)fail("初期VSI対応は8-bitグレー/RGB・2Dのみです");
 if(![0,2,3].includes(compression))fail("未対応のETS圧縮形式: "+compression);
 const bg=Array.from({length:3},(_,k)=>eh.getUint8(108+(channels===1?0:k)));
 const entries=await read(file,table,count*stride),levels=new Map();
 let plane=null;
 for(let n=0;n<count;n++){
  const p=n*stride;if(u(entries,p)!==ndim)fail("ETSタイルレコード不正");
  const x=i(entries,p+4),y=i(entries,p+8),level=u(entries,p+4*ndim),extra=[];
  for(let d=2;d<ndim-1;d++)extra.push(i(entries,p+4+4*d));
  const pk=extra.join(",");if(plane===null)plane=pk;if(pk!==plane)fail("複数Z/チャンネル/時刻のETSには未対応です");
  const pos=offset(entries,p+4+4*ndim),len=u(entries,p+12+4*ndim);
  if(level>30||!len||len>64*1024*1024||pos+len>file.size)fail("ETSタイル範囲が不正");
  let g=levels.get(level);if(!g){g={level,tiles:new Map(),minX:x,minY:y,maxX:x,maxY:y};levels.set(level,g)}
  const key=x+","+y;if(g.tiles.has(key))fail("ETSタイル座標が重複しています");
  g.tiles.set(key,{x,y,pos,len});g.minX=Math.min(g.minX,x);g.minY=Math.min(g.minY,y);g.maxX=Math.max(g.maxX,x);g.maxY=Math.max(g.maxY,y);
 }
 const base=levels.get(0);if(!base)fail("ETS原寸レベルがありません");
 let width=0,height=0,sizeSource="tile-grid";
 if(eh.byteLength>=196&&u(eh,184)>=2){width=u(eh,188);height=u(eh,192);if(width&&height)sizeSource="ets-header"}
 if(!width||!height){width=meta.width||0;height=meta.height||0;if(width&&height)sizeSource="vsi-meta"}
 const gridW=(base.maxX-base.minX+1)*tw,gridH=(base.maxY-base.minY+1)*th;
 if(!width||!height){width=gridW;height=gridH;sizeSource="tile-grid"}
 if(!Number.isSafeInteger(width)||!Number.isSafeInteger(height)||width<1||height<1||width>1e7||height>1e7)fail("ETS画像寸法が不正");
 const originKnown=Number.isFinite(meta.originX)&&Number.isFinite(meta.originY);
 const originX=originKnown?meta.originX:(base.minX<0||sizeSource==="tile-grid"?-base.minX*tw:0),originY=originKnown?meta.originY:(base.minY<0||sizeSource==="tile-grid"?-base.minY*th:0);
 return {file,width,height,bitDepth:channels*8,channels,compression,tw,th,bg,levels,sizeSource,originX,originY,originKnown,cache:new Map(),cacheBytes:0};
}
let worker=null,nextJob=0,pending=new Map();
function decodeJ2k(bytes,tw,th,channels){
 if(!worker){worker=new Worker(new URL("./vsi-jp2-worker.js",import.meta.url),{type:"module"});worker.onmessage=e=>{const p=pending.get(e.data.id);if(!p)return;pending.delete(e.data.id);e.data.error?p.reject(new Error(e.data.error)):p.resolve(e.data)};worker.onerror=e=>{for(const p of pending.values())p.reject(new Error(e.message||"JPEG2000 worker error"));pending.clear();worker.terminate();worker=null}}
 const id=++nextJob;return new Promise((resolve,reject)=>{pending.set(id,{resolve,reject});worker.postMessage({id,bytes,tw,th,channels},[bytes])})
}
function release(tile){tile.image?.close?.()}
export function closeEts(s){if(!s)return;s.closed=true;for(const t of s.cache.values())release(t);s.cache.clear();s.cacheBytes=0}
async function tile(s,level,t,signal){
 const key=level+":"+t.x+","+t.y;const found=s.cache.get(key);if(found){s.cache.delete(key);s.cache.set(key,found);return found.image}
 const blob=s.file.slice(t.pos,t.pos+t.len);let image;
 if(s.compression===2){image=await createImageBitmap(blob,{colorSpaceConversion:"none"});if(image.width>s.tw||image.height>s.th){image.close();fail("JPEGタイル寸法不一致")}}
 else {
  let data,w=s.tw,h=s.th;
  if(s.compression===3){const j=await decodeJ2k(await blob.arrayBuffer(),s.tw,s.th,s.channels);data=new Uint8ClampedArray(j.rgba);w=j.width;h=j.height}
  else {const raw=new Uint8Array(await blob.arrayBuffer());if(raw.length!==w*h*s.channels)fail("非圧縮ETSタイル長が不一致");data=new Uint8ClampedArray(w*h*4);for(let k=0;k<w*h;k++){const p=k*s.channels;data[k*4]=raw[p];data[k*4+1]=raw[p+(s.channels===1?0:1)];data[k*4+2]=raw[p+(s.channels===1?0:2)];data[k*4+3]=255}}
  image=await createImageBitmap(new ImageData(data,w,h));
 }
 if(signal?.aborted||s.closed){image.close();abort(signal);fail("ETS closed")}
 const bytes=image.width*image.height*4;
 const other=s.cache.get(key);if(other){image.close();return other.image}
 while(s.cacheBytes+bytes>MAX_CACHE&&s.cache.size){const k=s.cache.keys().next().value;const old=s.cache.get(k);s.cache.delete(k);s.cacheBytes-=old.bytes;release(old)}
 s.cache.set(key,{image,bytes});s.cacheBytes+=bytes;return image;
}
export async function decodeEtsRegion(s,rect,maxW=1600,maxH=1600,signal,onProgress=()=>{}){
 abort(signal);const x=Math.max(0,Math.floor(rect.x)),y=Math.max(0,Math.floor(rect.y)),w=Math.min(s.width-x,Math.ceil(rect.width)),h=Math.min(s.height-y,Math.ceil(rect.height));if(w<1||h<1)return null;
 const scale=Math.min(1,maxW/w,maxH/h),target=Math.floor(Math.log2(1/scale));
 const available=[...s.levels.keys()].sort((a,b)=>a-b);const level=available.filter(l=>l<=target).at(-1)??available[0],factor=2**level,g=s.levels.get(level);
 const ox=Math.round(s.originX/factor),oy=Math.round(s.originY/factor);
 const xa=Math.max(g.minX,Math.floor((x/factor-ox)/s.tw)),xb=Math.min(g.maxX,Math.ceil(((x+w)/factor-ox)/s.tw)-1),ya=Math.max(g.minY,Math.floor((y/factor-oy)/s.th)),yb=Math.min(g.maxY,Math.ceil(((y+h)/factor-oy)/s.th)-1);
 if(Math.max(0,xb-xa+1)*Math.max(0,yb-ya+1)>20000)fail("表示に必要なタイルが多すぎます（ピラミッド不足）");
 const c=document.createElement("canvas");c.width=Math.max(1,Math.round(w*scale));c.height=Math.max(1,Math.round(h*scale));const ctx=c.getContext("2d");ctx.fillStyle="rgb("+s.bg.join(",")+")";ctx.fillRect(0,0,c.width,c.height);ctx.setTransform(c.width/w,0,0,c.height/h,-x*c.width/w,-y*c.height/h);
 let n=0;const total=Math.max(1,(xb-xa+1)*(yb-ya+1));
 for(let ty=ya;ty<=yb;ty++)for(let tx=xa;tx<=xb;tx++){abort(signal);const t=g.tiles.get(tx+","+ty);if(t){const im=await tile(s,level,t,signal);abort(signal);ctx.drawImage(im,(tx*s.tw+ox)*factor,(ty*s.th+oy)*factor,im.width*factor,im.height*factor)}if(++n%8===0){onProgress(n/total);await new Promise(r=>setTimeout(r,0))}}
 onProgress(1);return {x,y,width:w,height:h,canvas:c,level};
}
