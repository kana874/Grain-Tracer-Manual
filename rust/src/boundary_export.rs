//! Shared SVG and preview PNG boundary export, independent of the GUI.
use crate::measure::{Stroke,stroke_interval};
use image::{RgbaImage,ImageEncoder};
use std::fmt::Write;
pub fn svg(strokes:&[Stroke],w:u32,h:u32)->Result<Vec<u8>,String>{
 let mut out=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n");
 for s in strokes{
  if s.color.len()!=7||!s.color.starts_with('#')||!s.color[1..].bytes().all(|b|b.is_ascii_hexdigit())||!s.width.is_finite()||s.width<=0.||!s.opacity.is_finite()||s.points.iter().any(|p|!p.x.is_finite()||!p.y.is_finite()){return Err("粒界データ不正".into());}
  write!(&mut out,"<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-opacity=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"",s.color,s.width,s.opacity.clamp(0.,1.)).unwrap();
  for p in &s.points{write!(&mut out,"{},{} ",p.x,p.y).unwrap();}out.push_str("\"/>\n");
 }out.push_str("</svg>");Ok(out.into_bytes())
}
fn over(p:&mut image::Rgba<u8>,rgb:[u8;3],a:f64){
 let da=f64::from(p[3])/255.;let oa=a+da*(1.-a);if oa<=0.{return;}
 for i in 0..3{p[i]=((f64::from(rgb[i])*a+f64::from(p[i])*da*(1.-a))/oa).round() as u8;}p[3]=(oa*255.).round() as u8;
}
pub fn png(mut im:RgbaImage,strokes:&[Stroke],w:u32,h:u32)->Result<Vec<u8>,String>{
 let (dw,dh)=im.dimensions();if w==0||h==0||dw==0||dh==0||u64::from(dw)*u64::from(dh)>25_000_000{return Err("PNG画像寸法上限".into());}
 let sx=f64::from(dw)/f64::from(w);let sy=f64::from(dh)/f64::from(h);
 for s in strokes{
  let n=u32::from_str_radix(s.color.trim_start_matches('#'),16).map_err(|_|"線色不正")?;let rgb=[(n>>16) as u8,(n>>8) as u8,n as u8];
  // Four subrows and four horizontal samples per pixel. Union each stroke
  // before blending so overlapping segments do not accumulate alpha.
  let sw=dw*4;let sh=dh*4;let rx=sx*4.;let ry=sy*4.;let r=s.width/2.;
  if !r.is_finite()||r<=0.||!s.opacity.is_finite(){return Err("線幅・不透明度不正".into());}
  let mut bands=vec![Vec::<(u32,u32)>::new();sh as usize];
  let mut work=0u64;
  for pair in s.points.windows(2){
   let(a,b)=(pair[0],pair[1]);if ![a.x,a.y,b.x,b.y].iter().all(|v|v.is_finite()){return Err("座標不正".into());}
   let lo=((a.y.min(b.y)-r)*ry-0.5).ceil().max(0.) as u32;let hi=((a.y.max(b.y)+r)*ry-0.5).floor().min(f64::from(sh-1));
   if hi<lo as f64{continue;}work+=hi as u64-u64::from(lo)+1;if work>50_000_000{return Err("PNG走査量上限".into());}
   for y in lo..=hi as u32{let yy=(f64::from(y)+0.5)/ry;
    if let Some((l,u))=stroke_interval(a.x,a.y-yy,b.x,b.y-yy,r,f64::from(w)){
     let x0=(l*rx-0.5).ceil().clamp(0.,f64::from(sw)) as u32;let x1=(u*rx-0.5).floor().min(f64::from(sw-1));
     if x1>=f64::from(x0){bands[y as usize].push((x0,x1 as u32));}
    }
   }
  }
  let mut coverage=vec![0u8;dw as usize];
  for y in 0..dh{
   coverage.fill(0);
   for row in &mut bands[(y*4) as usize..(y*4+4) as usize]{row.sort_unstable();let mut end:Option<u32>=None;
    for &(l,u) in row.iter(){let start=l.max(end.map_or(0,|v|v.saturating_add(1)));if start<=u{for x in start..=u{coverage[(x/4) as usize]+=1;}}end=Some(end.map_or(u,|v|v.max(u)));}
   }
   for (x,&c) in coverage.iter().enumerate(){if c>0{over(im.get_pixel_mut(x as u32,y),rgb,s.opacity.clamp(0.,1.)*f64::from(c)/16.);}}
  }
 }
 let mut out=vec![];image::codecs::png::PngEncoder::new(&mut out).write_image(im.as_raw(),dw,dh,image::ExtendedColorType::Rgba8).map_err(|e|e.to_string())?;Ok(out)
}
#[cfg(test)]mod tests{use super::*;use crate::measure::Point;
 #[test]fn transparent_round_join(){let s=Stroke{points:vec![Point{x:4.,y:4.},Point{x:12.,y:12.},Point{x:20.,y:4.}],width:4.,color:"#ff0000".into(),opacity:0.5};let b=png(RgbaImage::new(24,24),&[s.clone()],24,24).unwrap();let im=image::load_from_memory(&b).unwrap().to_rgba8();assert_eq!(im.get_pixel(12,11).0,[255,0,0,128]);assert_eq!(im.get_pixel(0,23)[3],0);let xml=String::from_utf8(svg(&[s],24,24).unwrap()).unwrap();assert!(xml.contains("stroke-linejoin=\"round\""));}
}
