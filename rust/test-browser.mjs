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
  // Native parity adds controls/settings, so dimensions may deliberately differ.
  assert.equal(await next.locator("#panel-"+tab).isVisible(),true);
  assert.equal(await next.locator("[role=tabpanel]:not([hidden])").count(),1);
  assert.ok((await next.locator("#view").boundingBox()).height>100);
  assert.deepEqual((await layout(next)).filter(r=>!r[0].startsWith("panel-")&&r[0]!=="view"&&r[0]!=="MAIN").map(r=>r[0]),(await layout(old)).filter(r=>!r[0].startsWith("panel-")&&r[0]!=="view"&&r[0]!=="MAIN").map(r=>r[0]));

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
 // Native feature parity: persist theme and font, adjust opacity by one integer step.
 await next.locator("#tab-settings").click();
 await next.locator("#uiTheme").selectOption("light");
 await next.getByRole("button",{name:"uiFont 増やす",exact:true}).click();
 assert.equal(await next.locator("#uiFontValue").textContent(),"15 pt");
 assert.equal(await next.locator("body").evaluate(el=>el.classList.contains("light-theme")),true);
 await next.reload();await next.waitForFunction(()=>window.grainTracerReady);
 assert.equal(await next.locator("#uiTheme").inputValue(),"light");
 assert.equal(await next.locator("#uiFont").inputValue(),"15");
 await next.locator("#uiReset").click();
 await next.locator("#tab-file").click();
 await next.locator("#image").setInputFiles({name:"test.bmp",mimeType:"image/bmp",buffer:bmp});
 await next.waitForFunction(()=>document.getElementById("info").textContent.includes("100 × 100"));
 await next.locator("#tab-view").click();
 await next.getByRole("button",{name:"opacity 減らす",exact:true}).click();
 assert.equal(await next.locator("#opacityValue").textContent(),"99%");
 await next.locator("#tab-file").click();
 async function getDownload(click,ext){const dl=await Promise.all([next.waitForEvent("download"),click()]).then(v=>v[0]);assert.ok(dl.suggestedFilename().endsWith(ext),dl.suggestedFilename());return readFile(await dl.path());}
 const svg=await getDownload(()=>next.locator("#svg").click(),".svg");
 assert.ok(svg.toString().includes("<svg"));
 const png=await getDownload(()=>next.locator("#mask").click(),".png");assert.equal(png.subarray(1,4).toString(),"PNG");
 await next.waitForFunction(()=>!document.getElementById("measureXlsx").disabled);
 await next.locator("#tab-measure").click();
 assert.equal(await next.locator("#measureXlsx").textContent(),"エクセル出力");
 assert.equal(await next.locator("#showMeasure").evaluate(el=>el.parentElement.classList.contains("measure-emphasis")),true);
 next.on("dialog",d=>d.accept());
 let count=0;const onDownload=()=>count++;next.on("download",onDownload);
 const xlsx=await getDownload(()=>next.locator("#measureXlsx").click(),".xlsx");assert.equal(xlsx.subarray(0,2).toString(),"PK");
 await next.waitForFunction(()=>document.getElementById("notice").textContent.includes("画像埋め込み済み"));
 const [appended]=await Promise.all([next.waitForEvent("download"),next.locator("#measureXlsxFile").setInputFiles({name:"test.xlsx",mimeType:"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",buffer:xlsx})]);assert.ok(appended.suggestedFilename().endsWith("_追記.xlsx"));
 await next.waitForFunction(()=>document.getElementById("notice").textContent.includes("画像埋め込み済み"));
 assert.equal(count,2,"Excel operations must not download separate JPG");next.off("download",onDownload);
 assert.deepEqual(errors,[]);
 console.log("Browser smoke: original ribbon tabs, native settings, BMP, tracing, measurements, PNG/SVG and Excel-only new/append passed.");
}finally{await browser.close();server.close();}
