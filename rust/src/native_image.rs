use crate::bitmap::{bmp_header,sample_row,BmpHeader};
use std::io::{Read,Seek,SeekFrom};
use std::{fs::File,path::{Path,PathBuf}};
use image::RgbaImage;

#[derive(Clone,Debug)]
pub struct BmpSource {pub path:PathBuf,pub header:BmpHeader}
impl BmpSource {
 pub fn open(path:&Path)->Result<Self,String>{
  let mut f=File::open(path).map_err(|e|e.to_string())?;
  let size=f.metadata().map_err(|e|e.to_string())?.len();
  let mut bytes=[0u8;54];f.read_exact(&mut bytes).map_err(|e|e.to_string())?;
  Ok(Self{path:path.into(),header:bmp_header(&bytes,size)?})
 }
 pub fn region(&self,x:u32,y:u32,w:u32,h:u32,max:u32)->Result<RgbaImage,String>{
  self.region_cancel(x,y,w,h,max,||false)
 }
 pub fn region_cancel(&self,x:u32,y:u32,w:u32,h:u32,max:u32,cancel:impl Fn()->bool)->Result<RgbaImage,String>{
  if cancel(){return Err("読み込みをキャンセルしました".into());}
  let a=&self.header;
  if w==0||h==0||max==0||x>=a.width||y>=a.height||w>a.width-x||h>a.height-y{return Err("BMP範囲不正".into());}
  let scale=1.0_f64.min(f64::from(max)/f64::from(w)).min(f64::from(max)/f64::from(h));
  let tw=(f64::from(w)*scale).round().max(1.0) as u32;let th=(f64::from(h)*scale).round().max(1.0) as u32;
  let n=u64::from(w)*u64::from(a.bytes_per_pixel);
  if n>64*1024*1024||u64::from(tw)*u64::from(th)>25_000_000{return Err("BMP行・出力バッファ上限".into());}
  let mut f=File::open(&self.path).map_err(|e|e.to_string())?;
  if f.metadata().map_err(|e|e.to_string())?.len()!=a.actual_file_size{return Err("元BMPのサイズが変更されました".into());}
  let mut row=vec![0u8;n as usize];let mut out=RgbaImage::new(tw,th);
  for ty in 0..th{if cancel(){return Err("読み込みをキャンセルしました".into());}
   let sy=y+(((f64::from(ty)+0.5)*f64::from(h)/f64::from(th)).floor() as u32).min(h-1);
   let fy=if a.top_down{sy}else{a.height-1-sy};
   let offset=u64::from(a.pixel_offset)+u64::from(fy)*a.row_stride+u64::from(x)*u64::from(a.bytes_per_pixel);
   f.seek(SeekFrom::Start(offset)).and_then(|_|f.read_exact(&mut row)).map_err(|e|e.to_string())?;
   let i=ty as usize*tw as usize*4;
   sample_row(&row,&mut out.as_mut()[i..i+tw as usize*4],w,u32::from(a.bytes_per_pixel),0).map_err(str::to_owned)?;
  }
  Ok(out)
 }
 pub fn preview(&self,max:u32)->Result<RgbaImage,String>{self.region(0,0,self.header.width,self.header.height,max)}
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn bottom_up_bmp(){
  let mut b=vec![0u8;70];b[0..2].copy_from_slice(b"BM");b[2..6].copy_from_slice(&70u32.to_le_bytes());b[10..14].copy_from_slice(&54u32.to_le_bytes());b[14..18].copy_from_slice(&40u32.to_le_bytes());b[18..22].copy_from_slice(&2i32.to_le_bytes());b[22..26].copy_from_slice(&2i32.to_le_bytes());b[26..28].copy_from_slice(&1u16.to_le_bytes());b[28..30].copy_from_slice(&24u16.to_le_bytes());b[54..60].copy_from_slice(&[0,0,255,0,255,0]);b[62..68].copy_from_slice(&[255,0,0,255,255,255]);
  let path=std::env::temp_dir().join(format!("graintracer-{}-test.bmp",std::process::id()));std::fs::write(&path,b).unwrap();
  let source=BmpSource::open(&path).unwrap();let image=source.preview(2).unwrap();
  assert_eq!(image.get_pixel(0,0).0,[0,0,255,255]);assert_eq!(image.get_pixel(1,1).0,[0,255,0,255]);
  assert_eq!(source.region(1,0,1,1,1).unwrap().get_pixel(0,0).0,[255,255,255,255]);std::fs::remove_file(path).unwrap();
 }
}
