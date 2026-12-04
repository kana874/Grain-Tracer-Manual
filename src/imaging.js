// Non-destructive RGB display adjustments and heuristic line-colour ranking.
const QUALITY_DEFAULTS=Object.freeze({brightness:0,contrast:0,saturation:0,sharpness:0});
const QUALITY_LIMITS={brightness:[-50,50],contrast:[-50,50],saturation:[-100,100],sharpness:[0,100]};
const bound=(v,a,b)=>Math.min(b,Math.max(a,v));
function normalizeQuality(q){
 const out={};for(const [k,[a,b]] of Object.entries(QUALITY_LIMITS))out[k]=Number.isFinite(q?.[k])?Math.round(bound(q[k],a,b)):0;return out;
}
function adjustPixels(data,w,h,settings){
 const q=normalizeQuality(settings),gain=1+q.contrast/100,offset=q.brightness*2.55,sat=1+q.saturation/100;
 if(q.brightness||q.contrast||q.saturation){
  for(let i=0;i<data.length;i+=4){const r=(data[i]-127.5)*gain+127.5+offset,g=(data[i+1]-127.5)*gain+127.5+offset,b=(data[i+2]-127.5)*gain+127.5+offset,l=.2126*r+.7152*g+.0722*b;data[i]=l+(r-l)*sat;data[i+1]=l+(g-l)*sat;data[i+2]=l+(b-l)*sat}
 }
 if(q.sharpness&&w>2&&h>2){
  const luma=new Float32Array(w*h);
  for(let p=0;p<luma.length;p++){const i=p*4;luma[p]=.2126*data[i]+.7152*data[i+1]+.0722*data[i+2]}
  const k=q.sharpness/100;
  for(let y=1;y<h-1;y++)for(let x=1;x<w-1;x++){
   const p=y*w+x,i=p*4;if(data[i+3]!==255||data[i-1]!==255||data[i+7]!==255||data[i-w*4+3]!==255||data[i+w*4+3]!==255)continue;
   const delta=k*(luma[p]-(luma[p-1]+luma[p+1]+luma[p-w]+luma[p+w])/4);
   data[i]+=delta;data[i+1]+=delta;data[i+2]+=delta;
  }
 }
 return data;
}
const linear=Array.from({length:256},(_,i)=>{const c=i/255;return c<=.04045?c/12.92:((c+.055)/1.055)**2.4});
function features(r,g,b){
 const R=linear[r],G=linear[g],B=linear[b],l=Math.cbrt(.4122214708*R+.5363325363*G+.0514459929*B),m=Math.cbrt(.2119034982*R+.6806995451*G+.1073969566*B),s=Math.cbrt(.0883024619*R+.2817188376*G+.6299787005*B);
 return [.2104542553*l+.793617785*m-.0040720468*s,1.9779984951*l-2.428592205*m+.4505937099*s,.0259040371*l+.7827717662*m-.808675766*s,.2126*R+.7152*G+.0722*B];
}
const PALETTE=[["黄","#ffff00"],["シアン","#00ffff"],["黄緑","#aaff00"],["緑","#00ff66"],["橙","#ff9800"],["赤","#ff3030"],["マゼンタ","#ff00ff"],["青","#3060ff"],["白","#ffffff"],["黒","#000000"],["紫","#a050ff"],["水色","#80d8ff"]];
function recommendColors(data){
 const samples=[];const step=Math.max(1,Math.ceil(data.length/4/4096));
 for(let p=0;p<data.length/4;p+=step){const i=p*4;if(data[i+3]>=240)samples.push(features(data[i],data[i+1],data[i+2]))}
 if(!samples.length)return [];
 return PALETTE.map(([name,hex])=>{
  const rgb=[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)),c=features(...rgb),scores=[];
  for(const s of samples){const contrast=(Math.max(c[3],s[3])+.05)/(Math.min(c[3],s[3])+.05);const delta=Math.hypot(c[0]-s[0],c[1]-s[1],c[2]-s[2]);scores.push(.55*Math.log(contrast)/Math.log(21)+.45*Math.min(1,delta/.65))}
  scores.sort((a,b)=>a-b);const at=p=>scores[Math.floor((scores.length-1)*p)];
  return {name,hex,score:.7*at(.15)+.3*at(.5)};
 }).sort((a,b)=>b.score-a.score).slice(0,4);
}
export {QUALITY_DEFAULTS,QUALITY_LIMITS,normalizeQuality,adjustPixels,recommendColors};
