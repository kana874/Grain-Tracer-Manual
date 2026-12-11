//! Classic uncompressed 8-bit TIFF, strip-backed region reads.
use std::{fs::File,io::{Read,Seek,SeekFrom},path::{Path,PathBuf},collections::HashMap};
use image::RgbaImage;
const LIMIT:u64=64*1024*1024;
fn read(f:&mut File,size:u64,pos:u64,n:u64)->Result<Vec<u8>,String>{
 if n>LIMIT||pos.checked_add(n).is_none_or(|v|v>size){return Err("TIFFデータ範囲不正".into());}
 let mut b=vec![0;n as usize];f.seek(SeekFrom::Start(pos)).and_then(|_|f.read_exact(&mut b)).map_err(|e|e.to_string())?;Ok(b)
}
fn unit(s:&str)->Option<f64>{match s.replace('μ',"µ").trim().to_lowercase().as_str(){"µm"|"um"|"micrometer"|"micrometre"|"micron"|"10^-6m^1"|"10^-6m"=>Some(1.),"nm"|"10^-9m^1"=>Some(0.001),"mm"|"10^-3m^1"=>Some(1000.),"m"|"10^0m^1"=>Some(1e6),_=>None}}
pub fn ome_calibration(s:&str,w:u32,h:u32)->Option<[f64;2]>{
 let doc=roxmltree::Document::parse(s).ok()?;let root=doc.root_element();if root.tag_name().name()!="OME"{return None;}
 let mut images=root.descendants().filter(|n|n.is_element()&&n.tag_name().name()=="Image");let im=images.next()?;if images.next().is_some(){return None;}
 let p=im.children().find(|n|n.is_element()&&n.tag_name().name()=="Pixels")?;
 if p.attribute("SizeX")?.parse::<u32>().ok()?!=w||p.attribute("SizeY")?.parse::<u32>().ok()?!=h{return None;}
 let x=p.attribute("PhysicalSizeX")?.parse::<f64>().ok()?*unit(p.attribute("PhysicalSizeXUnit").unwrap_or("µm"))?;
 let y=p.attribute("PhysicalSizeY")?.parse::<f64>().ok()?*unit(p.attribute("PhysicalSizeYUnit").unwrap_or("µm"))?;
 (x.is_finite()&&y.is_finite()&&x>0.&&y>0.).then_some([x,y])
}
#[derive(Clone,Debug)]
pub struct TiffSource{pub path:PathBuf,pub width:u32,pub height:u32,pub bit_depth:u32,pub calibration:Option<[f64;2]>,size:u64,channels:u32,photo:u32,rows:u32,offsets:Vec<u32>}
impl TiffSource{
 pub fn open(path:&Path)->Result<Self,String>{
  let mut f=File::open(path).map_err(|e|e.to_string())?;let size=f.metadata().map_err(|e|e.to_string())?.len();let head=read(&mut f,size,0,8)?;
  let le=match &head[..2]{b"II"=>true,b"MM"=>false,_=>return Err("TIFFヘッダー不正".into())};
  let u16at=|b:&[u8],i:usize|{let a=b[i..i+2].try_into().unwrap();if le{u16::from_le_bytes(a)}else{u16::from_be_bytes(a)}};
  let u32at=|b:&[u8],i:usize|{let a=b[i..i+4].try_into().unwrap();if le{u32::from_le_bytes(a)}else{u32::from_be_bytes(a)}};
  if u16at(&head,2)!=42{return Err("Classic TIFFのみ対応（BigTIFF非対応）".into());}
  let off=u64::from(u32at(&head,4));let count=u16at(&read(&mut f,size,off,2)?,0) as usize;
  if count==0||count>4096{return Err("TIFF IFD不正".into());}
  let ifd=read(&mut f,size,off+2,(count*12+4) as u64)?;let next=u32at(&ifd,count*12);
  let tags:HashMap<u16,(u16,u32,usize)>=(0..count).map(|i|{let p=i*12;(u16at(&ifd,p),(u16at(&ifd,p+2),u32at(&ifd,p+4),p+8))}).collect();
  let mut raw=|tag:u16|->Result<Option<(u16,u32,Vec<u8>)>,String>{let Some(&(t,n,p))=tags.get(&tag)else{return Ok(None);};
   let step=match t{1|2=>1,3=>2,4=>4,_=>return Err(format!("TIFFタグ形式未対応: {tag}"))};
   let bytes=u64::from(n)*step;if bytes>LIMIT||n>16*1024*1024{return Err("TIFFタグ上限".into());}
   let b=if bytes<=4{ifd[p..p+bytes as usize].to_vec()}else{read(&mut f,size,u64::from(u32at(&ifd,p)),bytes)?};Ok(Some((t,n,b)))};
  let mut vals=|tag:u16|->Result<Vec<u32>,String>{let Some((t,n,b))=raw(tag)?else{return Ok(vec![]);};if t==2{return Err("数値タグ不正".into());}
   Ok((0..n as usize).map(|i|match t{1=>b[i] as u32,3=>u16at(&b,i*2) as u32,_=>u32at(&b,i*4)}).collect())};
  macro_rules! one {($tag:expr,$default:expr)=>{vals($tag)?.first().copied().unwrap_or($default)}}
  let w=one!(256,0);let h=one!(257,0);let channels=one!(277,1);let photo=one!(262,u32::MAX);let rows=one!(278,h);
  let bits=vals(258)?;let formats=vals(339)?;
  if w==0||h==0||w>10_000_000||h>10_000_000||rows==0||one!(259,1)!=1||one!(284,1)!=1||one!(274,1)!=1||one!(317,1)!=1||bits.is_empty()||bits.iter().any(|&x|x!=8)||formats.iter().any(|&x|x!=1)||!matches!((channels,photo),(1,0)|(1,1)|(3,2)){return Err("TIFFは非圧縮8bit RGB/グレー・ストリップ・通常方向のみ対応".into());}
  let offsets=vals(273)?;let counts=vals(279)?;let strips=h.div_ceil(rows) as usize;let row_bytes=u64::from(w)*u64::from(channels);
  if offsets.len()!=strips||counts.len()!=strips||row_bytes>LIMIT{return Err("TIFFストリップ範囲不正".into());}
  for (i,(&o,&n)) in offsets.iter().zip(&counts).enumerate(){let y=i as u64*u64::from(rows);if o<8||u64::from(n)<(u64::from(h)-y).min(u64::from(rows))*row_bytes||u64::from(o)+u64::from(n)>size{return Err("TIFFストリップ範囲不正".into());}}
  let calibration=if next==0{raw(270).ok().flatten().filter(|(t,_,_)|*t==2).and_then(|(_,_,b)|ome_calibration(String::from_utf8_lossy(&b).trim_end_matches('\0'),w,h))}else{None};
  Ok(Self{path:path.into(),width:w,height:h,bit_depth:channels*8,calibration,size,channels,photo,rows,offsets})
 }
 pub fn region(&self,x:u32,y:u32,w:u32,h:u32,max:u32)->Result<RgbaImage,String>{
  self.region_cancel(x,y,w,h,max,||false)
 }
 pub fn region_cancel(&self,x:u32,y:u32,w:u32,h:u32,max:u32,cancel:impl Fn()->bool)->Result<RgbaImage,String>{
  if cancel(){return Err("読み込みをキャンセルしました".into());}
  if w==0||h==0||max==0||x>=self.width||y>=self.height||w>self.width-x||h>self.height-y{return Err("TIFF範囲不正".into());}
  let scale=1.0_f64.min(f64::from(max)/f64::from(w)).min(f64::from(max)/f64::from(h));let tw=(f64::from(w)*scale).round().max(1.) as u32;let th=(f64::from(h)*scale).round().max(1.) as u32;
  if u64::from(tw)*u64::from(th)>25_000_000{return Err("TIFF出力上限".into());}
  let mut f=File::open(&self.path).map_err(|e|e.to_string())?;if f.metadata().map_err(|e|e.to_string())?.len()!=self.size{return Err("元TIFFサイズ変更".into());}
  let mut out=RgbaImage::new(tw,th);let row_bytes=u64::from(self.width)*u64::from(self.channels);
  let fmt=if self.channels==3{1}else if self.photo==0{3}else{2};
  for j in 0..th{if cancel(){return Err("読み込みをキャンセルしました".into());}let sy=y+(((f64::from(j)+0.5)*f64::from(h)/f64::from(th)).floor() as u32).min(h-1);
   let strip=sy/self.rows;let pos=u64::from(self.offsets[strip as usize])+u64::from(sy%self.rows)*row_bytes+u64::from(x)*u64::from(self.channels);
   let row=read(&mut f,self.size,pos,u64::from(w)*u64::from(self.channels))?;
   let i=j as usize*tw as usize*4;crate::bitmap::sample_row(&row,&mut out.as_mut()[i..i+tw as usize*4],w,self.channels,fmt).map_err(str::to_owned)?;
  }Ok(out)
 }
 pub fn preview(&self,max:u32)->Result<RgbaImage,String>{self.region(0,0,self.width,self.height,max)}
}
#[cfg(test)]mod tests{use super::*;#[test]fn ome_units(){assert_eq!(ome_calibration(r#"<OME><Image><Pixels SizeX="10" SizeY="20" PhysicalSizeX="500" PhysicalSizeY="0.5" PhysicalSizeXUnit="nm" PhysicalSizeYUnit="µm"/></Image></OME>"#,10,20),Some([0.5,0.5]));}}

#[cfg(test)]
mod file_tests{
 use super::*;
 #[test]fn uncompressed_strips_region(){
  // Little-endian 3x2 grayscale TIFF, two rows in two strips.
  let tags=[(256u16,4u16,1u32,3u32),(257,4,1,2),(258,3,1,8),(259,3,1,1),(262,3,1,1),(273,4,2,134),(277,3,1,1),(278,4,1,1),(279,4,2,142),(284,3,1,1)];
  let mut b=vec![0u8;156];b[..2].copy_from_slice(b"II");b[2..4].copy_from_slice(&42u16.to_le_bytes());b[4..8].copy_from_slice(&8u32.to_le_bytes());b[8..10].copy_from_slice(&(tags.len() as u16).to_le_bytes());
  for(i,(tag,t,n,v))in tags.into_iter().enumerate(){let p=10+i*12;b[p..p+2].copy_from_slice(&tag.to_le_bytes());b[p+2..p+4].copy_from_slice(&t.to_le_bytes());b[p+4..p+8].copy_from_slice(&n.to_le_bytes());b[p+8..p+12].copy_from_slice(&v.to_le_bytes());}
  b[134..138].copy_from_slice(&150u32.to_le_bytes());b[138..142].copy_from_slice(&153u32.to_le_bytes());b[142..146].copy_from_slice(&3u32.to_le_bytes());b[146..150].copy_from_slice(&3u32.to_le_bytes());b[150..156].copy_from_slice(&[1,2,3,4,5,6]);
  let path=std::env::temp_dir().join(format!("graintracer-tiff-{}.tif",std::process::id()));std::fs::write(&path,b).unwrap();
  let s=TiffSource::open(&path).unwrap();assert_eq!((s.width,s.height),(3,2));let im=s.region(1,0,2,2,2).unwrap();assert_eq!(im.get_pixel(0,0).0,[2,2,2,255]);assert_eq!(im.get_pixel(1,1).0,[6,6,6,255]);std::fs::remove_file(path).unwrap();
 }
}
