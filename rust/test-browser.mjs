import { chromium } from "playwright";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import assert from "node:assert/strict";
const dist=resolve("dist"),legacy=resolve("../index.html");
const server=createServer(async(req,res)=>{
 try{
  const url=new URL(req.url,"http://localhost");
  const path=url.pathname==="/legacy/"?legacy:resolve(dist,url.pathname.replace(/^\/rust\//,"")||"index.html");
  if(path!==legacy&&!path.startsWith(dist+"/")){res.writeHead(404);res.end();return}
  const mime=path.endsWith(".wasm")?"application/wasm":path.endsWith(".js")?"text/javascript":path.endsWith(".html")?"text/html":"application/octet-stream";
  res.writeHead(200,{"Content-Type":mime});res.end(await readFile(path));
 }catch{res.writeHead(404);res.end()}
});
await new Promise(r=>server.listen(0,"127.0.0.1",r));
const url="http://127.0.0.1:"+server.address().port;
const browser=await chromium.launch({headless:true});
try{
 const ctxs=await Promise.all([browser.newContext({viewport:{width:1280,height:900}}),browser.newContext({viewport:{width:1280,height:900}})]);
 const [old,next]=await Promise.all(ctxs.map(c=>c.newPage()));
 const errors=[];next.on("pageerror",e=>errors.push(e.message));
 await Promise.all([old.goto(url+"/legacy/"),next.goto(url+"/rust/")]);
 await Promise.all([old.waitForFunction(()=>window.grainTracerReady),next.waitForFunction(()=>window.grainTracerReady&&window.grainTracerRustEngine)]);
 const layout=page=>page.evaluate(()=>Array.from(document.querySelectorAll("#titlebar,#ribbonTabs,[role=tabpanel],#noticebar,main,#view,footer")).map(el=>{
  const r=el.getBoundingClientRect(),s=getComputedStyle(el);
  return [el.id||el.tagName,Math.round(r.x),Math.round(r.y),Math.round(r.width),Math.round(r.height),s.display,s.backgroundColor,s.color,s.fontFamily];
 }));
 for(const tab of ["file","draw","edit","view","quality","scale","measure","plan"]){
  await Promise.all([old.locator("#tab-"+tab).click(),next.locator("#tab-"+tab).click()]);
  assert.deepEqual(await layout(next),await layout(old),"layout of "+tab);
 }
 const size=100,stride=size*3,bmp=Buffer.alloc(54+stride*size,128);
 bmp.write("BM",0);bmp.writeUInt32LE(bmp.length,2);bmp.writeUInt32LE(0,6);bmp.writeUInt32LE(54,10);bmp.writeUInt32LE(40,14);bmp.writeInt32LE(size,18);bmp.writeInt32LE(size,22);bmp.writeUInt16LE(1,26);bmp.writeUInt16LE(24,28);bmp.writeUInt32LE(0,30);bmp.writeUInt32LE(stride*size,34);
 for(const page of [old,next]){
  await page.locator("#tab-file").click();
  await page.locator("#image").setInputFiles({name:"test.bmp",mimeType:"image/bmp",buffer:bmp});
  await page.waitForFunction(()=>document.getElementById("info").textContent.includes("100 × 100"));
  await page.locator("#tab-draw").click();
  await page.locator('[data-tool="poly"]').click();
  const r=await page.locator("#view").boundingBox(),z=Math.min(r.width/size,r.height/size)*0.96;
  const x=r.x+r.width/2,y=r.y+r.height/2;
  await page.mouse.click(x,y-40*z);
  await page.mouse.click(x,y+40*z);
  await page.mouse.click(x,y+40*z,{button:"right"});
  await page.locator("#tab-measure").click();
 }
 const text=async page=>page.locator("#measureSummary").textContent();
 assert.equal(await text(next),await text(old));
 assert.ok((await text(next)).includes("交点"));
 for(const page of [old,next])await page.locator("#tab-plan").click();
 await Promise.all([old.locator("#planAuto").click(),next.locator("#planAuto").click()]);
 for(const page of [old,next])await page.waitForFunction(()=>document.getElementById("notice").textContent.includes("暫定検出"));
 assert.equal(await next.locator("#planCounts").textContent(),await old.locator("#planCounts").textContent());
 assert.deepEqual(errors,[]);
 console.log("Browser smoke: all eight original ribbon layouts, BMP, tracing, intercept and Worker planimetry passed.");
}finally{await browser.close();server.close();}
