//! Append a measurement block to the active worksheet at package level.
//! Untouched ZIP parts are copied byte-for-byte after decompression.
use std::{collections::BTreeMap,io::{Cursor,Read,Write}};
use roxmltree::{Document,Node};
use zip::{ZipArchive,ZipWriter,write::SimpleFileOptions,CompressionMethod};
const S:&str="http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R:&str="http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P:&str="http://schemas.openxmlformats.org/package/2006/relationships";
const C:&str="http://schemas.openxmlformats.org/package/2006/content-types";
const X:&str="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A:&str="http://schemas.openxmlformats.org/drawingml/2006/main";
const ROW_LIMIT:u32=1_048_576;
type Parts=BTreeMap<String,Vec<u8>>;
fn xml<'a>(p:&'a Parts,n:&str)->Result<&'a str,String>{std::str::from_utf8(p.get(n).ok_or_else(||format!("XLSX部品なし: {n}"))?).map_err(|e|e.to_string())}
fn doc(s:&str)->Result<Document<'_>,String>{Document::parse(s).map_err(|e|e.to_string())}
fn child<'a,'b>(n:Node<'a,'b>,name:&str)->Option<Node<'a,'b>>{n.children().find(|n|n.is_element()&&n.tag_name().name()==name)}
fn esc(v:&str)->String{v.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&apos;")}
fn num(n:Option<&str>)->u32{n.and_then(|n|n.parse().ok()).unwrap_or(0)}
fn row_number(s:&str)->u32{num(Some(s.trim_end_matches('$').trim_start_matches(|c:char|!c.is_ascii_digit())))}
fn col_name(mut n:usize)->String{let mut s=String::new();while n>0{n-=1;s.insert(0,(b'A'+(n%26) as u8) as char);n/=26;}s}
fn col_number(s:&str)->usize{s.trim_start_matches('$').chars().take_while(|c|c.is_ascii_uppercase()).fold(0usize,|n,c|n.saturating_mul(26).saturating_add(c as usize-'A' as usize+1))}
fn resolve(base:&str,target:&str)->Result<String,String>{
 let mut a:Vec<&str>=if target.starts_with('/') {vec![]}else{base.rsplit_once('/').map(|(p,_)|p.split('/').collect()).unwrap_or_default()};
 if target.contains('\\')||target.contains(':')||target.contains('%'){return Err("外部または未対応の参照".into());}
 for part in target.trim_start_matches('/').split('/'){match part{""|"."=>{},".."=>{a.pop().ok_or("不正な参照")?;},p=>a.push(p)}}
 Ok(a.join("/"))
}
fn rel_path(part:&str)->String{let (dir,name)=part.rsplit_once('/').unwrap_or(("",part));format!("{dir}/_rels/{name}.rels")}
fn unique(p:&Parts,prefix:&str,suffix:&str)->String{for i in 1.. {let n=format!("{prefix}{i}{suffix}");if !p.contains_key(&n)&&!p.contains_key(&rel_path(&n)){return n;}}unreachable!()}
fn insert_children(xml:&str,node:Node<'_,'_>,addition:&str)->Result<String,String>{
 let r=node.range();let frag=&xml[r.clone()];
 if frag.ends_with("/>"){
  let name=frag[1..].split(|c:char|c.is_whitespace()||c=='/'||c=='>').next().ok_or("XML要素名なし")?;
  let end=r.end-2;Ok(format!("{}>{addition}</{name}>{}",&xml[..end],&xml[r.end..]))
 }else{let end=r.start+frag.rfind("</").ok_or("XML終了タグなし")?;Ok(format!("{}{addition}{}",&xml[..end],&xml[end..]))}
}
fn add_root(xml:&str,addition:&str)->Result<String,String>{let d=doc(xml)?;insert_children(xml,d.root_element(),addition)}
fn new_rels()->String{format!("<Relationships xmlns=\"{P}\"/>")}
fn relation(xml:&str,id:&str,kind:&str)->Result<String,String>{
 let d=doc(xml)?;let n=d.root_element().children().find(|n|n.is_element()&&n.attribute("Id")==Some(id)).ok_or("関連部品が見つかりません")?;
 if n.attribute("Type")!=Some(&format!("{R}/{kind}"))||n.attribute("TargetMode")==Some("External"){return Err("外部または不正な関連部品".into());}
 Ok(n.attribute("Target").ok_or("Targetなし")?.to_owned())
}
fn add_rel(xml:&str,kind:&str,target:&str)->Result<(String,String),String>{
 let d=doc(xml)?;let root=d.root_element();if root.tag_name().namespace()!=Some(P){return Err("関係XML不正".into());}
 let id=(1..).map(|i|format!("rId{i}")).find(|id|!root.children().any(|n|n.attribute("Id")==Some(id.as_str()))).unwrap();
 let addition=format!("<Relationship xmlns=\"{P}\" Id=\"{id}\" Type=\"{R}/{kind}\" Target=\"{}\"/>",esc(target));
 Ok((insert_children(xml,root,&addition)?,id))
}
fn content_type(xml:&str,part:&str,kind:&str)->Result<String,String>{
 let d=doc(xml)?;let root=d.root_element();if root.children().any(|n|n.attribute("PartName")==Some(part)){return Ok(xml.into());}
 add_root(xml,&format!("<Override xmlns=\"{C}\" PartName=\"{}\" ContentType=\"{kind}\"/>",esc(part)))
}
fn image_type(xml:&str)->Result<String,String>{
 let d=doc(xml)?;let root=d.root_element();if let Some(n)=root.children().find(|n|n.attribute("Extension")==Some("jpeg")){if n.attribute("ContentType")!=Some("image/jpeg"){return Err("既存JPEG ContentType不正".into());}return Ok(xml.into());}
 let addition=format!("<Default xmlns=\"{C}\" Extension=\"jpeg\" ContentType=\"image/jpeg\"/>");
 // Defaults must precede Overrides.
 if let Some(n)=root.children().find(|n|n.is_element()&&n.tag_name().name()=="Override"){let pos=n.range().start;Ok(format!("{}{addition}{}",&xml[..pos],&xml[pos..]))}else{add_root(xml,&addition)}
}
fn append_style(xml:&str,group:&str,items:&[String])->Result<(String,usize),String>{
 let d=doc(xml)?;let n=child(d.root_element(),group).ok_or_else(||format!("XLSXスタイル不足: {group}"))?;
 let old=n.children().filter(|n|n.is_element()).count();
 let mut out=insert_children(xml,n,&items.join(""))?;
 // count is optional in OOXML; update its original attribute without reserializing other XML.
 if let Some(a)=n.attribute_node("count"){let r=a.range();out.replace_range(r, &format!("count=\"{}\"",old+items.len()));}
 Ok((out,old))
}
#[derive(Clone,Copy)]
struct Styles{title:usize,header:usize,normal:[usize;3],total:[usize;3]}
fn add_styles(xml:&str)->Result<(String,Styles),String>{
 let d=doc(xml)?;if d.root_element().tag_name().namespace()!=Some(S){return Err("Strict XLSX非対応".into());}
 let font=|bold:bool,color:&str,size:u32|format!("<font xmlns=\"{S}\">{}<sz val=\"{size}\"/><color rgb=\"{color}\"/><name val=\"Yu Gothic\"/></font>",if bold{"<b/>"}else{""});
 let (xml,f)=append_style(xml,"fonts",&[font(false,"FF202830",11),font(true,"FF202830",11),font(true,"FFFFFFFF",11),font(true,"FF20354C",12)])?;
 let fill=|c:&str|format!("<fill xmlns=\"{S}\"><patternFill patternType=\"solid\"><fgColor rgb=\"{c}\"/><bgColor indexed=\"64\"/></patternFill></fill>");
 let(xml,g)=append_style(&xml,"fills",&[fill("FF35536C"),fill("FFE3EDF5")])?;
 let border=format!("<border xmlns=\"{S}\">{}<diagonal/></border>",["left","right","top","bottom"].iter().map(|n|format!("<{n} style=\"thin\"><color rgb=\"FFD5DEE7\"/></{n}>")).collect::<String>());
 let(xml,b)=append_style(&xml,"borders",&[border])?;
 // Built-in number format 2 is 0.00. Allocate a custom 0.0 format safely.
 let d=doc(&xml)?;let root=d.root_element();let nf=child(root,"numFmts");
 let one=nf.and_then(|n|n.children().find(|n|n.attribute("formatCode")==Some("0.0"))).map(|n|num(n.attribute("numFmtId")));
 let (xml,one)=if let Some(id)=one{(xml.clone(),id)}else{
  let id=(164..).find(|id|!nf.is_some_and(|n|n.children().any(|v|num(v.attribute("numFmtId"))==*id))).unwrap();
  let node=format!("<numFmt xmlns=\"{S}\" numFmtId=\"{id}\" formatCode=\"0.0\"/>");
  if nf.is_some(){(append_style(&xml,"numFmts",&[node])?.0,id)}else{
   let pos=child(root,"fonts").ok_or("fontsなし")?.range().start;
   (format!("{}<numFmts xmlns=\"{S}\" count=\"1\">{node}</numFmts>{}",&xml[..pos],&xml[pos..]),id)
  }
 };
 let xf=|fmt:u32,font:usize,fill:usize,border:usize,wrap:bool|format!("<xf xmlns=\"{S}\" numFmtId=\"{fmt}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\"><alignment vertical=\"center\" wrapText=\"{}\"/></xf>",u8::from(wrap));
 let mut items=vec![xf(0,f+3,0,0,false),xf(0,f+2,g,b,true)];
 for id in [0,one,2]{items.push(xf(id,f,0,b,false));}
 for id in [0,one,2]{items.push(xf(id,f+1,g+1,b,false));}
 let(xml,id)=append_style(&xml,"cellXfs",&items)?;
 Ok((xml,Styles{title:id,header:id+1,normal:[id+2,id+3,id+4],total:[id+5,id+6,id+7]}))
}
fn occupied_bottom(sheet:&str,drawing:&str)->Result<u32,String>{
 let sd=doc(sheet)?;let root=sd.root_element();let data=child(root,"sheetData").ok_or("sheetDataなし")?;
 let mut last=0;let mut heights=BTreeMap::new();let default=child(root,"sheetFormatPr").and_then(|n|n.attribute("defaultRowHeight")).and_then(|s|s.parse::<f64>().ok()).unwrap_or(15.)*12700.;
 if !default.is_finite()||default<=0.{return Err("行高さ不正".into());}
 for r in data.children().filter(|n|n.is_element()&&n.tag_name().name()=="row"){let row=num(r.attribute("r"));last=last.max(row);if row==0||row>ROW_LIMIT{return Err("行番号不正".into());}let h=if r.attribute("hidden")==Some("1"){0.}else{r.attribute("ht").and_then(|s|s.parse::<f64>().ok()).map(|v|v*12700.).unwrap_or(default)};if !h.is_finite()||h<0.{return Err("行高さ不正".into());}heights.insert(row-1,h);}
 if let Some(n)=child(root,"mergeCells"){for m in n.children().filter(|n|n.is_element()){last=last.max(row_number(m.attribute("ref").unwrap_or("").rsplit(':').next().unwrap_or("")));}}
 let end_at=|start:u32,mut emu:f64|->Result<u32,String>{if !emu.is_finite()||emu<0.||start>=ROW_LIMIT{return Err("画像位置不正".into());}for r in start..ROW_LIMIT{emu-=heights.get(&r).copied().unwrap_or(default);if emu<=0.{return Ok(r+1);}}Err("画像が行上限を超過".into())};
 let dd=doc(drawing)?;if dd.root_element().tag_name().namespace()!=Some(X){return Err("描画形式不正".into());}
 for a in dd.root_element().children().filter(|n|n.is_element()){
  let from=child(a,"from");let to=child(a,"to");let ext=child(a,"ext");let pos=child(a,"pos");
  let read=|s:Option<&str>|s.and_then(|s|s.parse::<f64>().ok()).ok_or("画像位置不正".to_owned());
  match a.tag_name().name(){
   "twoCellAnchor"=>{let to=to.ok_or("画像アンカー不正")?;let r=child(to,"row").and_then(|n|n.text()).and_then(|s|s.parse::<u32>().ok()).ok_or("画像行不正")?;last=last.max(r.saturating_add(1));}
   "oneCellAnchor"=>{let from=from.ok_or("画像アンカー不正")?;let r=child(from,"row").and_then(|n|n.text()).and_then(|s|s.parse::<u32>().ok()).ok_or("画像行不正")?;let y=read(child(from,"rowOff").and_then(|n|n.text()).or(Some("0")))?;let cy=read(ext.and_then(|n|n.attribute("cy")))?;last=last.max(end_at(r,y+cy)?);}
   "absoluteAnchor"=>{last=last.max(end_at(0,read(pos.and_then(|n|n.attribute("y")))?+read(ext.and_then(|n|n.attribute("cy")))?)?);}
   _=>{}
  }
 }if last>=ROW_LIMIT{return Err("追記先行上限".into());}Ok(last)
}
fn rows_xml(rows:&[Vec<String>],title:&str,start:u32,styles:Styles)->String{
 let mut out=String::new();
 for (i,values) in std::iter::once(vec![title.to_owned()]).chain(rows.iter().cloned()).enumerate(){
  let row=start+i as u32;let total=i>1&&(values.first().is_some_and(|v|v=="全体平均")||rows.len()==2);
  out.push_str(&format!("<row xmlns=\"{S}\" r=\"{row}\" ht=\"{}\" customHeight=\"1\">",if i==0{23.}else if i==1{32.}else{18.75}));
  for(j,v)in values.iter().enumerate(){if v.is_empty(){continue;}let number=if i>=2{v.parse::<f64>().ok().filter(|v|v.is_finite())}else{None};
   let k=if number.is_some(){if j==3{2}else if j==1||j==4{1}else if rows[0][j].starts_with("平均粒面積")||rows[0][j].starts_with("粒数密度"){2}else{0}}else{0};
   let style=if i==0{styles.title}else if i==1{styles.header}else if total{styles.total[k]}else{styles.normal[k]};let addr=format!("{}{row}",col_name(j+1));
   if let Some(n)=number{out.push_str(&format!("<c r=\"{addr}\" s=\"{style}\"><v>{n}</v></c>"));}
   else{out.push_str(&format!("<c r=\"{addr}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",esc(v)));}
  }out.push_str("</row>");
 }out
}
fn picture(id:u32,rid:&str,row:u32,jpg:[u32;2],title:&str)->String{
 let cx=530u64*9525;let cy=(cx as f64*jpg[1] as f64/jpg[0] as f64).round() as u64;
 format!("<xdr:oneCellAnchor xmlns:xdr=\"{X}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\"><xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx=\"{cx}\" cy=\"{cy}\"/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"{} 測定画像\"/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:oneCellAnchor>",esc(title))
}
pub fn append(existing:&[u8],rows:&[Vec<String>],jpg:&[u8],size:[u32;2],title:&str)->Result<Vec<u8>,String>{
 if existing.len()>100*1024*1024||size.contains(&0)||rows.is_empty()||rows[0].is_empty()||rows.iter().any(|r|r.len()!=rows[0].len()){return Err("追記入力上限または不正".into());}
 let mut zip=ZipArchive::new(Cursor::new(existing)).map_err(|e|e.to_string())?;let mut p=Parts::new();let mut total=0u64;
 for i in 0..zip.len(){let mut f=zip.by_index(i).map_err(|e|e.to_string())?;if f.is_dir(){continue;}let name=f.name().to_owned();let lower=name.to_ascii_lowercase();
  if f.enclosed_name().is_none()||name.contains('\\')||lower.starts_with("_xmlsignatures/")||lower.ends_with("vbaproject.bin"){return Err("署名・マクロ・不正パスを含むブックは非対応".into());}
  total=total.checked_add(f.size()).ok_or("展開サイズ不正")?;if total>512*1024*1024{return Err("XLSX展開サイズ上限".into());}
  let mut b=vec![];f.read_to_end(&mut b).map_err(|e|e.to_string())?;if p.insert(name,b).is_some(){return Err("XLSX部品重複".into());}
 }
 let wb=xml(&p,"xl/workbook.xml")?;let rel=xml(&p,"xl/_rels/workbook.xml.rels")?;let d=doc(wb)?;let root=d.root_element();
 if root.tag_name().namespace()!=Some(S)||child(root,"workbookProtection").is_some(){return Err("Strict・保護ブック非対応".into());}
 let active=num(child(root,"bookViews").and_then(|n|child(n,"workbookView")).and_then(|n|n.attribute("activeTab"))) as usize;
 let sheets=child(root,"sheets").ok_or("シートなし")?.children().filter(|n|n.is_element()&&n.tag_name().name()=="sheet").collect::<Vec<_>>();
 let visible=|n:&&Node<'_,'_>|matches!(n.attribute("state"),None|Some("visible"));
 let selected=sheets.get(active).filter(visible).or_else(||sheets.iter().find(visible)).ok_or("表示シートなし")?;
 let sheet_part=resolve("xl/workbook.xml",&relation(rel,selected.attribute((R,"id")).ok_or("シートIDなし")?,"worksheet")?)?;
 let rel_doc=doc(rel)?;let sty=rel_doc.root_element().children().find(|n|n.attribute("Type")==Some(&format!("{R}/styles"))).ok_or("スタイル参照なし")?;
 let style_part=resolve("xl/workbook.xml",sty.attribute("Target").ok_or("スタイルTargetなし")?)?;
 let (style_xml,styles)=add_styles(xml(&p,&style_part)?)?;
 let mut sheet=xml(&p,&sheet_part)?.to_owned();let sd=doc(&sheet)?;
 if child(sd.root_element(),"sheetProtection").is_some(){return Err("保護シート非対応".into());}
 let sheet_rel_part=rel_path(&sheet_part);
 let mut sheet_rel=if p.contains_key(&sheet_rel_part){xml(&p,&sheet_rel_part)?.to_owned()}else{new_rels()};
 let mut ct=xml(&p,"[Content_Types].xml")?.to_owned();
 let (drawing_part,mut drawing,drawing_rel)=if let Some(n)=child(sd.root_element(),"drawing"){
  let part=resolve(&sheet_part,&relation(&sheet_rel,n.attribute((R,"id")).ok_or("描画IDなし")?,"drawing")?)?;
  let drawing=xml(&p,&part)?.to_owned();let rel=xml(&p,&rel_path(&part))?.to_owned();(part,drawing,rel)
 }else{
  let part=unique(&p,"xl/drawings/drawing",".xml");let(r,id)=add_rel(&sheet_rel,"drawing",&format!("/{part}"))?;sheet_rel=r;
  let element=format!("<drawing xmlns=\"{S}\" xmlns:r=\"{R}\" r:id=\"{id}\"/>");
  let root=sd.root_element();let after=["legacyDrawing","legacyDrawingHF","picture","oleObjects","controls","webPublishItems","tableParts","extLst"];
  sheet=if let Some(n)=root.children().find(|n|n.is_element()&&after.contains(&n.tag_name().name())){let pos=n.range().start;format!("{}{element}{}",&sheet[..pos],&sheet[pos..])}else{insert_children(&sheet,root,&element)?};
  ct=content_type(&ct,&format!("/{part}"),"application/vnd.openxmlformats-officedocument.drawing+xml")?;
  (part,format!("<xdr:wsDr xmlns:xdr=\"{X}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\"/>"),new_rels())
 };
 let bottom=occupied_bottom(&sheet,&drawing)?;let start=if bottom==0{1}else{bottom+2};let last=start+rows.len() as u32;
 if last>=ROW_LIMIT.saturating_sub(100){return Err("追記行不足".into());}
 let d=doc(&sheet)?;let root=d.root_element();let data=child(root,"sheetData").ok_or("sheetDataなし")?;
 sheet=insert_children(&sheet,data,&rows_xml(rows,title,start,styles))?;
 let d=doc(&sheet)?;let root=d.root_element();let dim=child(root,"dimension");
 let old=dim.and_then(|n|n.attribute("ref")).unwrap_or("A1");let end=old.rsplit(':').next().unwrap_or("A1");
 let dim_text=format!("<dimension xmlns=\"{S}\" ref=\"{}:{}{}\"/>",esc(old.split(':').next().unwrap_or("A1")),col_name(rows[0].len().max(col_number(end))),last.max(row_number(end)));
 if let Some(n)=dim{let range=n.range();sheet.replace_range(range,&dim_text);}else{let pos=child(root,"sheetViews").or_else(||child(root,"sheetFormatPr")).or_else(||child(root,"sheetData")).ok_or("dimension位置不正")?.range().start;sheet.insert_str(pos,&dim_text);}
 let image_part=unique(&p,"xl/media/graintracer-image",".jpeg");ct=image_type(&ct)?;
 let(drawing_rel,rid)=add_rel(&drawing_rel,"image",&format!("/{image_part}"))?;
 let d=doc(&drawing)?;let id=d.root_element().descendants().filter(|n|n.is_element()&&n.tag_name().name()=="cNvPr").map(|n|num(n.attribute("id"))).max().unwrap_or(0).checked_add(1).ok_or("描画ID上限")?;
 drawing=add_root(&drawing,&picture(id,&rid,last,size,title))?;
 // Recheck that the added picture fits even with custom/hidden rows.
 occupied_bottom(&sheet,&drawing)?;
 for (part,content) in [("[Content_Types].xml".to_owned(),ct),(sheet_part,sheet),(sheet_rel_part,sheet_rel),(style_part,style_xml),(drawing_part.clone(),drawing),(rel_path(&drawing_part),drawing_rel)]{p.insert(part,content.into_bytes());}
 p.insert(image_part,jpg.to_vec());
 let mut writer=ZipWriter::new(Cursor::new(Vec::new()));let options=SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
 for (name,b) in p{writer.start_file(name,options).map_err(|e|e.to_string())?;writer.write_all(&b).map_err(|e|e.to_string())?;}
 Ok(writer.finish().map_err(|e|e.to_string())?.into_inner())
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn xml_insert_and_count(){let s="<fonts count=\"1\"><font/></fonts>";let d=doc(s).unwrap();assert_eq!(insert_children(s,d.root_element(),"<font/>").unwrap(),"<fonts count=\"1\"><font/><font/></fonts>");assert_eq!(add_root("<a/>","<b/>").unwrap(),"<a><b/></a>");}
 #[test]fn append_to_generated_workbook(){
  let mut book=rust_xlsxwriter::Workbook::new();book.add_worksheet().write_string(0,0,"keep me").unwrap();let b=book.save_to_buffer().unwrap();
  let im=image::RgbImage::from_pixel(2,2,image::Rgb([1,2,3]));let mut jpg=vec![];image::codecs::jpeg::JpegEncoder::new(&mut jpg).encode_image(&im).unwrap();
  let rows=vec![vec!["測定線".into(),"測定値".into()],vec!["H1".into(),"12".into()]];
  let out=append(&b,&rows,&jpg,[2,2],"test").unwrap();
  let out=append(&out,&rows,&jpg,[2,2],"second").unwrap();
  let mut z=ZipArchive::new(Cursor::new(out)).unwrap();let mut s=String::new();z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut s).unwrap();
  let d=doc(&s).unwrap();assert!(d.root_element().descendants().any(|n|n.text()==Some("second")));assert!(d.root_element().descendants().any(|n|n.attribute("r")==Some("A1")));
 }
}

pub fn new_workbook(rows:&[Vec<String>],jpg:&[u8],size:[u32;2],stem:&str)->Result<Vec<u8>,String>{
    let mut book=rust_xlsxwriter::Workbook::new();let ws=book.add_worksheet();ws.set_name("測定結果").map_err(|e|e.to_string())?;
    let widths:Vec<f64>=if rows.first().is_some_and(|r|r.len()==17){vec![14.,18.,18.,18.,27.,18.,18.,20.,23.,23.,36.,20.,18.,32.,16.,20.,20.]}else{vec![16.,23.,18.,18.,27.,22.,24.,18.,18.,23.,23.,36.,18.,18.,24.,18.,22.,30.,20.,20.]};
    for (i,w) in widths.into_iter().enumerate(){ws.set_column_width(i as u16,w).map_err(|e|e.to_string())?;}
    ws.set_zoom(70);
    let base=book.save_to_buffer().map_err(|e|e.to_string())?;
    append(&base,rows,jpg,size,stem)
}
