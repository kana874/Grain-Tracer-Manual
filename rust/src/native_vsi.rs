//! Disk-backed Olympus ETS reader. Never expands the full slide.
use std::{collections::{BTreeMap,HashMap},fs::{self,File},io::{Read,Seek,SeekFrom},path::{Path,PathBuf}};
use image::{Rgba,RgbaImage};
use std::sync::{Arc,Mutex};
const CACHE_LIMIT:usize=128*1024*1024;
#[derive(Debug,Default)]
struct TileCache{items:HashMap<u64,(Arc<RgbaImage>,u64)>,bytes:usize,clock:u64}
impl TileCache{
 fn get(&mut self,key:u64)->Option<Arc<RgbaImage>>{self.clock+=1;let (im,age)=self.items.get_mut(&key)?;*age=self.clock;Some(im.clone())}
 fn insert(&mut self,key:u64,im:Arc<RgbaImage>){let n=im.as_raw().len();if n>CACHE_LIMIT||self.items.contains_key(&key){return;}while self.bytes+n>CACHE_LIMIT{let Some(k)=self.items.iter().min_by_key(|(_,(_,age))|*age).map(|(k,_)|*k)else{break;};if let Some((v,_))=self.items.remove(&k){self.bytes-=v.as_raw().len();}}self.clock+=1;self.bytes+=n;self.items.insert(key,(im,self.clock));}
}
const LIMIT:u64=64*1024*1024;
fn read(f:&mut File,off:u64,n:u64,size:u64)->Result<Vec<u8>,String>{
 if n>LIMIT||off.checked_add(n).is_none_or(|end|end>size){return Err("ETS/VSIの範囲外データ".into());}
 let mut b=vec![0;n as usize];f.seek(SeekFrom::Start(off)).and_then(|_|f.read_exact(&mut b)).map_err(|e|e.to_string())?;Ok(b)
}
fn u(b:&[u8],p:usize)->u32{u32::from_le_bytes(b[p..p+4].try_into().unwrap())}
fn i(b:&[u8],p:usize)->i32{u(b,p) as i32}
fn q(b:&[u8],p:usize)->u64{u64::from_le_bytes(b[p..p+8].try_into().unwrap())}
#[derive(Clone,Debug,Default)]
pub struct Meta{pub width:u32,pub height:u32,pub origin:Option<(i32,i32)>,pub calibration:Option<[f64;2]>}
#[derive(Clone,Debug)]
pub struct Choice{pub vsi:Option<PathBuf>,pub ets:PathBuf,pub stack:Option<u32>}
fn ext(p:&Path,e:&str)->bool{p.extension().is_some_and(|s|s.to_string_lossy().eq_ignore_ascii_case(e))}
pub fn discover(path:&Path)->Result<Vec<Choice>,String>{discover_paths(&[path.to_owned()],||false)}
pub fn discover_paths(paths:&[PathBuf],cancel:impl Fn()->bool)->Result<Vec<Choice>,String>{
 use std::collections::{BTreeSet,BTreeMap};
 let mut files=BTreeSet::new();let mut dirs=Vec::new();
 for p in paths{
  if p.is_dir(){dirs.push(p.clone());}
  else if ext(p,"vsi"){files.insert(p.clone());let stem=p.file_stem().unwrap_or_default().to_string_lossy();let d=p.with_file_name(format!("_{stem}_"));if d.is_dir(){dirs.push(d);}}
  else if ext(p,"ets"){files.insert(p.clone());}
 }
 let mut visited=0usize;
 while let Some(dir)=dirs.pop(){
  if cancel(){return Err("検索をキャンセルしました".into());}
  for entry in fs::read_dir(&dir).map_err(|e|format!("{}: {e}",dir.display()))?{
   if cancel(){return Err("検索をキャンセルしました".into());}
   let e=entry.map_err(|e|e.to_string())?;let ty=e.file_type().map_err(|e|e.to_string())?;
   visited+=1;if visited>1_000_000{return Err("フォルダ検索上限".into());}
   if ty.is_symlink(){continue;}
   // Canonicalize directories and never follow junctions outside the selected tree.
   if ty.is_dir(){#[cfg(windows)]{use std::os::windows::fs::MetadataExt;if e.metadata().map_err(|e|e.to_string())?.file_attributes()&0x400!=0{continue;}}dirs.push(e.path());}
   else if ty.is_file()&&(ext(&e.path(),"vsi")||ext(&e.path(),"ets")){files.insert(e.path());}
  }
 }
 let mut sets=BTreeMap::new();
 for p in files.iter().filter(|p|ext(p,"vsi")){
  let stem=p.file_stem().unwrap_or_default().to_string_lossy();
  sets.insert(p.with_file_name(format!("_{stem}_")).to_string_lossy().to_lowercase(),p.clone());
 }
 let mut out=vec![];
 for p in files.iter().filter(|p|ext(p,"ets")){
  let mut vsi=None;let mut stack=None;
  if let Some(parent)=p.parent(){let name=parent.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
   if let Some(n)=name.strip_prefix("stack").and_then(|s|s.parse::<u32>().ok()){if let Some(root)=parent.parent(){if let Some(v)=sets.get(&root.to_string_lossy().to_lowercase()){vsi=Some(v.clone());stack=Some(n);}}}
  }
  out.push(Choice{vsi,ets:p.clone(),stack});
 }
 out.sort_by(|a,b|b.vsi.is_some().cmp(&a.vsi.is_some()).then_with(||fs::metadata(&b.ets).map(|m|m.len()).unwrap_or(0).cmp(&fs::metadata(&a.ets).map(|m|m.len()).unwrap_or(0))).then(a.ets.cmp(&b.ets)));
 if out.is_empty(){Err("関連するETSが見つかりません。VSIと _画像名_/stack*/ の両方を保存してください。".into())}else{Ok(out)}
}
#[derive(Clone)]
struct Node{tag:u32,flags:u32,start:usize,len:usize}
pub fn metadata(path:Option<&Path>,stack:Option<u32>)->Meta{
 let (Some(path),Some(stack))=(path,stack)else{return Meta::default()};
 let Ok(mut f)=File::open(path)else{return Meta::default()};
 let Ok(size)=f.metadata().map(|m|m.len())else{return Meta::default()};
 let Ok(b)=read(&mut f,0,size.min(32*1024*1024),size)else{return Meta::default()};
 fn walk(b:&[u8],base:usize,end:usize,inside:bool,parent:u32,stack:u32,depth:u32,vis:&mut usize,nodes:&mut Vec<Node>){
  if depth>30||base.checked_add(24).is_none_or(|p|p>end)||&b[base..base+4]!=b"\x18\x00IS"{return;}
  let count=u(b,base+16);if count>100000{return;}
  let mut rel=u(b,base+8) as usize;let mut seen=std::collections::HashSet::new();
  for _ in 0..count{
   if rel==0||!seen.insert(rel)||*vis>=200000{return;}*vis+=1;
   let Some(p)=base.checked_add(rel)else{return};if p<base+24||p.checked_add(16).is_none_or(|n|n>end){return;}
   let flags=u(b,p);let tag=u(b,p+4);let next=u(b,p+8) as usize;let len=u(b,p+12) as usize;
   let indexed=flags&0x08000000!=0;let start=p+16+if indexed{4}else{0};if start>end{return;}
   let index=if indexed{Some(u(b,p+16))}else{None};let selected=inside||(tag==2001&&index==Some(stack));
   let limit=if next==0{end}else{end.min(base.saturating_add(next))};if start>limit{return;}
   if flags&0x80000000!=0{walk(b,start,limit,selected,tag,stack,depth+1,vis,nodes)}
   else if inside&&flags&0x40000000==0&&len<=limit-start&&((tag==2053&&len==16)||(tag==2410&&len==8)||(parent==2005&&((tag==2019&&len==16)||(tag==2020&&len>0&&len<=128)))){nodes.push(Node{tag,flags,start,len});}
   rel=next;
  }
 }
 let mut nodes=vec![];let mut visited=0;walk(&b,8,b.len(),false,0,stack,0,&mut visited,&mut nodes);
 let unique=|tag:u32|->Option<&Node>{let mut n=nodes.iter().filter(|n|n.tag==tag);let a=n.next()?;n.all(|v|b[v.start..v.start+v.len]==b[a.start..a.start+a.len]).then_some(a)};
 let mut m=Meta::default();
 if let Some(n)=unique(2053){let(w,h)=(i(&b,n.start+8),i(&b,n.start+12));if w>0&&h>0{m.width=w as u32;m.height=h as u32;}}
 if let Some(n)=unique(2410){m.origin=Some((i(&b,n.start),i(&b,n.start+4)));}
 if let(Some(s),Some(t))=(unique(2019),unique(2020)){
  if matches!(s.flags&0xfff,0x104|0x10c|0x117){
   let raw=&b[t.start..t.start+t.len];let unit=if matches!(t.flags&0xfff,0xd|0x200)||raw.get(1)==Some(&0){String::from_utf16_lossy(&raw.chunks_exact(2).map(|v|u16::from_le_bytes([v[0],v[1]])).collect::<Vec<_>>())}else{String::from_utf8_lossy(raw).into_owned()};
   let unit=unit.replace('\0',"").replace('μ',"µ").to_lowercase().chars().filter(|c|!c.is_whitespace()).collect::<String>();
   let factor=match unit.as_str(){"µm"|"um"|"micrometer"|"micrometre"|"micron"|"10^-6m^1"|"10^-6m"=>1.,"nm"|"10^-9m^1"=>0.001,"mm"|"10^-3m^1"=>1000.,"m"|"10^0m^1"=>1e6,_=>0.};
   let x=f64::from_le_bytes(b[s.start..s.start+8].try_into().unwrap())*factor;
   let y=f64::from_le_bytes(b[s.start+8..s.start+16].try_into().unwrap())*factor;
   if x.is_finite()&&y.is_finite()&&x>0.&&y>0.{m.calibration=Some([x,y]);}
  }
 }m
}
#[derive(Clone,Debug)]
struct Tile{pos:u64,len:u32}
#[derive(Clone,Debug)]
struct Level{tiles:HashMap<(i32,i32),Tile>,min_x:i32,min_y:i32,max_x:i32,max_y:i32}
#[derive(Clone,Debug)]
pub struct EtsSource{pub path:PathBuf,pub vsi_path:Option<PathBuf>,pub stack:Option<u32>,pub bit_depth:u32,pub width:u32,pub height:u32,pub calibration:Option<[f64;2]>,pub origin_known:bool,pub estimated_size:bool,size:u64,tw:u32,th:u32,channels:u32,compression:u32,bg:[u8;3],origin:(i64,i64),levels:Arc<BTreeMap<u32,Level>>,cache:Arc<Mutex<TileCache>>}
impl EtsSource{
 pub fn open(c:&Choice)->Result<Self,String>{
  let meta=metadata(c.vsi.as_deref(),c.stack);let mut f=File::open(&c.ets).map_err(|e|e.to_string())?;let size=f.metadata().map_err(|e|e.to_string())?.len();
  let sis=read(&mut f,0,64,size)?;if &sis[0..4]!=b"SIS\0"||u(&sis,4)!=64{return Err("未対応のSISヘッダー".into());}
  let ndim=u(&sis,12) as usize;let eo=q(&sis,16);let table=q(&sis,32);let count=u(&sis,40) as u64;
  if !(3..=8).contains(&ndim)||count==0{return Err("未対応のETS次元/タイル数".into());}
  let stride=20+4*ndim;let eh=read(&mut f,eo,232.min(size.saturating_sub(eo)),size)?;
  if eh.len()<112||&eh[..4]!=b"ETS\0"{return Err("ETSヘッダー不正".into());}
  let channels=u(&eh,12);let compression=u(&eh,20);let(tw,th)=(u(&eh,28),u(&eh,32));
  if u(&eh,8)!=2||!matches!(channels,1|3)||u(&eh,36)!=1||tw==0||th==0||u64::from(tw)*u64::from(th)>16*1024*1024||!matches!(compression,0|2|3){return Err("未対応のETS画素・圧縮形式".into());}
  let bg=if channels==1{[eh[108];3]}else{[eh[108],eh[109],eh[110]]};
  let records=read(&mut f,table,count*stride as u64,size)?;let mut levels=BTreeMap::<u32,Level>::new();let mut plane:Option<Vec<i32>>=None;
  for rec in records.chunks_exact(stride){
   if u(rec,0) as usize!=ndim{return Err("ETSタイルレコード不正".into());}
   let (x,y)=(i(rec,4),i(rec,8));let level=u(rec,4*ndim);let extra=(2..ndim-1).map(|d|i(rec,4+4*d)).collect::<Vec<_>>();
   if plane.as_ref().is_some_and(|p|*p!=extra){return Err("複数Z/チャンネル/時刻には未対応".into());}if plane.is_none(){plane=Some(extra);}
   let pos=q(rec,4+4*ndim);let len=u(rec,12+4*ndim);
   if level>30||len==0||u64::from(len)>LIMIT||pos.checked_add(u64::from(len)).is_none_or(|n|n>size){return Err("ETSタイル範囲不正".into());}
   let g=levels.entry(level).or_insert_with(||Level{tiles:HashMap::new(),min_x:x,min_y:y,max_x:x,max_y:y});
   if g.tiles.insert((x,y),Tile{pos,len}).is_some(){return Err("ETSタイル座標重複".into());}g.min_x=g.min_x.min(x);g.min_y=g.min_y.min(y);g.max_x=g.max_x.max(x);g.max_y=g.max_y.max(y);
  }
  let base=levels.get(&0).ok_or("ETS原寸レベルがありません")?;
  let mut w=0u64;let mut h=0u64;
  if eh.len()>=196&&u(&eh,184)>=2{w=u(&eh,188) as u64;h=u(&eh,192) as u64;}
  if w==0||h==0{w=meta.width as u64;h=meta.height as u64;}
  let estimated_size=w==0||h==0;
  if estimated_size{w=(i64::from(base.max_x)-i64::from(base.min_x)+1) as u64*u64::from(tw);h=(i64::from(base.max_y)-i64::from(base.min_y)+1) as u64*u64::from(th);}
  if w==0||h==0||w>10_000_000||h>10_000_000{return Err("ETS画像寸法不正".into());}
  let origin_known=meta.origin.is_some();let origin=meta.origin.map(|(x,y)|(i64::from(x),i64::from(y))).unwrap_or((if base.min_x<0||estimated_size{-i64::from(base.min_x)*i64::from(tw)}else{0},if base.min_y<0||estimated_size{-i64::from(base.min_y)*i64::from(th)}else{0}));
  let calibration=if !estimated_size&&(meta.width==0||meta.width as u64==w)&&(meta.height==0||meta.height as u64==h){meta.calibration}else{None};
  Ok(Self{path:c.ets.clone(),vsi_path:c.vsi.clone(),stack:c.stack,bit_depth:channels*8,width:w as u32,height:h as u32,calibration,origin_known,estimated_size,size,tw,th,channels,compression,bg,origin,levels:Arc::new(levels),cache:Arc::new(Mutex::new(TileCache::default()))})
 }
 fn tile(&self,f:&mut File,t:&Tile)->Result<Arc<RgbaImage>,String>{
  if let Ok(mut c)=self.cache.lock(){if let Some(im)=c.get(t.pos){return Ok(im);}}
  let im=Arc::new(self.decode_tile(f,t)?);if let Ok(mut c)=self.cache.lock(){c.insert(t.pos,im.clone());}Ok(im)
 }
 fn decode_tile(&self,f:&mut File,t:&Tile)->Result<RgbaImage,String>{
  let b=read(f,t.pos,u64::from(t.len),self.size)?;
  match self.compression{
   0=>{if b.len() as u64!=u64::from(self.tw)*u64::from(self.th)*u64::from(self.channels){return Err("非圧縮ETSタイル長不一致".into());}
    let mut out=RgbaImage::new(self.tw,self.th);for(p,v)in out.pixels_mut().zip(b.chunks_exact(self.channels as usize)){*p=if self.channels==1{Rgba([v[0],v[0],v[0],255])}else{Rgba([v[0],v[1],v[2],255])};}Ok(out)}
   2=>{let mut r=image::ImageReader::with_format(std::io::Cursor::new(b),image::ImageFormat::Jpeg);let mut l=image::Limits::default();l.max_image_width=Some(self.tw);l.max_image_height=Some(self.th);l.max_alloc=Some(128*1024*1024);r.limits(l);let im=r.decode().map_err(|e|e.to_string())?.to_rgba8();if im.width()>self.tw||im.height()>self.th{return Err("JPEGタイル寸法不一致".into());}Ok(im)}
   3=>{
    use hayro_jpeg2000::{Image,DecodeSettings,DecoderContext};
    let im=Image::new(&b,&DecodeSettings::default()).map_err(|e|format!("JPEG 2000: {e:?}"))?;
    let(w,h)=(im.width(),im.height());
    if w==0||h==0||w>self.tw||h>self.th||im.has_alpha()||im.original_bit_depth()!=8||u32::from(im.color_space().num_channels())!=self.channels{return Err("JPEG 2000タイル寸法/色形式不一致".into());}
    let mut ctx=DecoderContext::default();let decoded=im.decode(&mut ctx).map_err(|e|format!("JPEG 2000: {e:?}"))?;
    let raw=decoded.data_u8().map_err(|e|format!("JPEG 2000: {e:?}"))?;
    if raw.len() as u64!=u64::from(w)*u64::from(h)*u64::from(self.channels){return Err("JPEG 2000画素数不一致".into());}
    let mut out=RgbaImage::new(w,h);for(p,v)in out.pixels_mut().zip(raw.chunks_exact(self.channels as usize)){*p=if self.channels==1{Rgba([v[0],v[0],v[0],255])}else{Rgba([v[0],v[1],v[2],255])};}Ok(out)
   }
   _=>Err("未対応圧縮".into())
  }
 }
 pub fn detail_level(&self,w:u32,h:u32,max:u32)->u32{
  let scale=1.0_f64.min(f64::from(max)/f64::from(w.max(1))).min(f64::from(max)/f64::from(h.max(1)));
  let target=(1.0/scale).log2().floor() as u32;
  self.levels.range(..=target).next_back().or_else(||self.levels.first_key_value()).map(|(k,_)|*k).unwrap_or(0)
 }
 pub fn file_size(&self)->u64{self.size}
 pub fn level_count(&self)->usize{self.levels.len()}
 pub fn compression_name(&self)->&'static str{match self.compression{0=>"非圧縮",2=>"JPEG",3=>"JPEG 2000",_=>"不明"}}
 pub fn region(&self,x:u32,y:u32,w:u32,h:u32,max:u32)->Result<RgbaImage,String>{
  self.region_cancel(x,y,w,h,max,||false)
 }
 pub fn region_cancel(&self,x:u32,y:u32,w:u32,h:u32,max:u32,cancel:impl Fn()->bool)->Result<RgbaImage,String>{
  if cancel(){return Err("読み込みをキャンセルしました".into());}
  if w==0||h==0||max==0||x>=self.width||y>=self.height||w>self.width-x||h>self.height-y{return Err("ETS範囲不正".into());}
  let scale=1.0_f64.min(f64::from(max)/f64::from(w)).min(f64::from(max)/f64::from(h));let level=self.detail_level(w,h,max);
  let g=self.levels.get(&level).ok_or("ETSレベルなし")?;
  let factor=2_f64.powi(level as i32);let ox=(self.origin.0 as f64/factor).round();let oy=(self.origin.1 as f64/factor).round();
  let xa=(((f64::from(x)/factor-ox)/f64::from(self.tw)).floor() as i32).max(g.min_x);let xb=(((f64::from(x+w)/factor-ox)/f64::from(self.tw)).ceil() as i32).saturating_sub(1).min(g.max_x);
  let ya=(((f64::from(y)/factor-oy)/f64::from(self.th)).floor() as i32).max(g.min_y);let yb=(((f64::from(y+h)/factor-oy)/f64::from(self.th)).ceil() as i32).saturating_sub(1).min(g.max_y);
  if (i64::from(xb)-i64::from(xa)+1).max(0).saturating_mul((i64::from(yb)-i64::from(ya)+1).max(0))>20000{return Err("表示タイル数上限（ピラミッド不足）".into());}
  let(dw,dh)=((f64::from(w)*scale).round().max(1.) as u32,(f64::from(h)*scale).round().max(1.) as u32);
  if u64::from(dw)*u64::from(dh)>25_000_000{return Err("ETS出力上限".into());}
  let mut out=RgbaImage::from_pixel(dw,dh,Rgba([self.bg[0],self.bg[1],self.bg[2],255]));let mut f=File::open(&self.path).map_err(|e|e.to_string())?;
  if f.metadata().map_err(|e|e.to_string())?.len()!=self.size{return Err("元ETSサイズ変更".into());}
  for ty in ya..=yb{for tx in xa..=xb{if cancel(){return Err("読み込みをキャンセルしました".into());}
   let Some(t)=g.tiles.get(&(tx,ty))else{continue;};let im=self.tile(&mut f,t)?;
   let left=(f64::from(tx)*f64::from(self.tw)+ox)*factor;let top=(f64::from(ty)*f64::from(self.th)+oy)*factor;
   let sx=f64::from(dw)/f64::from(w);let sy=f64::from(dh)/f64::from(h);
   let x0=((left-f64::from(x))*sx).floor().clamp(0.,f64::from(dw)) as u32;
   let x1=((left+f64::from(im.width())*factor-f64::from(x))*sx).ceil().clamp(0.,f64::from(dw)) as u32;
   let y0=((top-f64::from(y))*sy).floor().clamp(0.,f64::from(dh)) as u32;
   let y1=((top+f64::from(im.height())*factor-f64::from(y))*sy).ceil().clamp(0.,f64::from(dh)) as u32;
   for dy in y0..y1{let iy=((f64::from(y)+(f64::from(dy)+0.5)/sy-top)/factor).floor();if iy<0.||iy>=f64::from(im.height()){continue;}
    for dx in x0..x1{let ix=((f64::from(x)+(f64::from(dx)+0.5)/sx-left)/factor).floor();if ix>=0.&&ix<f64::from(im.width()){out.put_pixel(dx,dy,*im.get_pixel(ix as u32,iy as u32));}}
   }
  }}Ok(out)
 }
 pub fn preview(&self,max:u32)->Result<RgbaImage,String>{self.region(0,0,self.width,self.height,max)}
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn synthetic_uncompressed_ets(){
  let root=std::env::temp_dir().join(format!("graintracer-ets-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let p=root.join("test.ets");
  let mut b=vec![0u8;340];let put=|b:&mut[u8],i:usize,v:u32|b[i..i+4].copy_from_slice(&v.to_le_bytes());
  b[..4].copy_from_slice(b"SIS\0");put(&mut b,4,64);put(&mut b,12,3);put(&mut b,16,64);put(&mut b,32,296);put(&mut b,40,1);
  b[64..68].copy_from_slice(b"ETS\0");put(&mut b,72,2);put(&mut b,76,3);put(&mut b,92,2);put(&mut b,96,2);put(&mut b,100,1);
  put(&mut b,248,2);put(&mut b,252,2);put(&mut b,256,2);put(&mut b,296,3);put(&mut b,312,328);put(&mut b,320,12);
  b[328..340].copy_from_slice(&[255,0,0,0,255,0,0,0,255,255,255,255]);fs::write(&p,&b).unwrap();
  let c=discover(&p).unwrap().remove(0);let s=EtsSource::open(&c).unwrap();let im=s.preview(2).unwrap();assert_eq!(im.get_pixel(0,0).0,[255,0,0,255]);assert_eq!(im.get_pixel(1,1).0,[255,255,255,255]);fs::remove_dir_all(root).unwrap();
 }
}

#[cfg(test)]mod discovery_tests{use super::*;#[test]fn nested_and_unpaired(){let root=std::env::temp_dir().join(format!("grain-discovery-{}",std::process::id()));let sub=root.join("nested");let stack=sub.join("_sample_").join("stack10000");fs::create_dir_all(&stack).unwrap();fs::write(sub.join("sample.vsi"),b"vsi").unwrap();fs::write(stack.join("frame_t.ets"),b"ets").unwrap();fs::write(sub.join("other.ets"),b"ets").unwrap();let choices=discover(&root).unwrap();assert_eq!(choices.len(),2);assert_eq!(choices[0].stack,Some(10000));assert!(choices[1].vsi.is_none());assert!(discover_paths(&[root.clone()],||true).is_err());fs::remove_dir_all(root).unwrap();}}
