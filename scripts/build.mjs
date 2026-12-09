import {readFileSync,writeFileSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {dirname,resolve} from "node:path";
const root=resolve(dirname(fileURLToPath(import.meta.url)),"..");
const read=p=>readFileSync(resolve(root,p),"utf8");
function bundleModule(code, names, transform=x=>x){
 const clean=transform(code).replace(/^export (?=(?:async )?function |class )/gm,"");
 return "(()=>{\n"+clean+"\nreturn {"+names.join(",")+"};\n})()";
}
function build(read){
 const worker=read("src/vendor/jpeg2000.js").replace(/^export \{ JpxImage \};?\s*$/m,"")+"\n"+read("src/vsi-jp2-worker.js").replace(/^import .*$/gm,"");
 if(/^\s*(import|export)\s/m.test(worker))throw Error("Unresolved worker module");
 const modules=[
 ["bmp",["parseBmpHeader","decodeBmpPreview","computePreviewSize","decodeBmpRegion"],x=>x],
 ["storage",["saveAutosave","loadAutosave"],x=>x],
 ["fingerprint",["fingerprintSource"],x=>x],
 ["imaging",["QUALITY_DEFAULTS","QUALITY_LIMITS","normalizeQuality","adjustPixels","recommendColors"],x=>x.replace(/^export \{[^\n]+\};\s*$/m,"")],
 ["vsi",["discoverVsi","readVsiMeta","parseEts","decodeEtsRegion","closeEts"],x=>x.replace('new Worker(new URL("./vsi-jp2-worker.js",import.meta.url),{type:"module"})','makeJp2Worker()')]
 ];
 const app=read("src/app.js").replace(/^import .*$/gm,"");
 let out="(()=>{\n'use strict';\nconst makeJp2Worker=()=>{const url=URL.createObjectURL(new Blob(["+JSON.stringify(worker)+"],{type:'text/javascript'}));try{return new Worker(url)}finally{URL.revokeObjectURL(url)}};\n";
 for(const [file,names,transform] of modules)out+="const {"+names.join(",")+"}="+bundleModule(read("src/"+file+".js"),names,transform)+";\n";
 out+=app+"\n})();";
 if(/^\s*(import|export)\s/m.test(out)||out.includes("import.meta.url"))throw Error("Unresolved app module");
 const template=read("src/index.template.html");
 if(!template.includes("<!-- APP_BUNDLE -->"))throw Error("Template marker missing");
 return template.replace("<!-- APP_BUNDLE -->",()=>"<script>\n"+read("src/vendor/jszip.min.js").replace(/<\/script/gi,"<\\/script")+"\n</script>\n<script>\n"+out.replace(/<\/script/gi,"<\\/script")+"\n</script>");
}
writeFileSync(resolve(root,"index.html"),build(read));
