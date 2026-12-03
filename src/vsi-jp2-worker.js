import {JpxImage} from "./vendor/jpeg2000.js";
self.onmessage=e=>{
 const {id,bytes,tw,th,channels}=e.data;
 try{
  const j=new JpxImage();j.failOnCorruptedImage=true;j.parse(new Uint8Array(bytes));
  const w=j.width,h=j.height,n=j.componentsCount;
  if(!Number.isInteger(w)||!Number.isInteger(h)||w<1||h<1||w>tw||h>th||n!==channels||![1,3].includes(n))throw Error("JPEG2000タイル寸法/成分不一致");
  const rgba=new Uint8ClampedArray(w*h*4),covered=new Uint8Array(w*h);
  for(const t of j.tiles){
   if(t.left<0||t.top<0||t.left+t.width>w||t.top+t.height>h||t.items.length!==t.width*t.height*n)throw Error("JPEG2000内部タイル範囲不正");
   for(let y=0;y<t.height;y++)for(let x=0;x<t.width;x++){const p=(y*t.width+x)*n,k=(t.top+y)*w+t.left+x;covered[k]=1;rgba[k*4]=t.items[p];rgba[k*4+1]=t.items[p+(n===1?0:1)];rgba[k*4+2]=t.items[p+(n===1?0:2)];rgba[k*4+3]=255}
  }
  if(covered.some(x=>!x))throw Error("JPEG2000内部タイル欠損");
  self.postMessage({id,width:w,height:h,rgba:rgba.buffer},[rgba.buffer]);
 }catch(err){self.postMessage({id,error:err.message||String(err)})}
};
