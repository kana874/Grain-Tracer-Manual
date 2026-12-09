use serde::Serialize;
fn clamp_byte(v:f64)->u8 {v.clamp(0.0,255.0).round_ties_even() as u8}
pub fn adjust(data:&mut [u8],w:u32,h:u32,b:f64,c:f64,s:f64,k:f64)->Result<(),&'static str>{
    let n=(w as usize).checked_mul(h as usize).ok_or("Invalid image size")?;
    if n.checked_mul(4)!=Some(data.len()){return Err("Invalid RGBA size");}
    let gain=1.0+c/100.0;let offset=b*2.55;let sat=1.0+s/100.0;
    if b!=0.0||c!=0.0||s!=0.0 {
        for p in data.chunks_exact_mut(4){
            let r=(f64::from(p[0])-127.5)*gain+127.5+offset;
            let g=(f64::from(p[1])-127.5)*gain+127.5+offset;
            let b=(f64::from(p[2])-127.5)*gain+127.5+offset;
            let l=0.2126*r+0.7152*g+0.0722*b;
            p[0]=clamp_byte(l+(r-l)*sat);p[1]=clamp_byte(l+(g-l)*sat);p[2]=clamp_byte(l+(b-l)*sat);
        }
    }
    let w=w as usize;let h=h as usize;
    if k!=0.0&&w>2&&h>2{
        let luma:Vec<f32>=data.chunks_exact(4).map(|p|(0.2126*f64::from(p[0])+0.7152*f64::from(p[1])+0.0722*f64::from(p[2])) as f32).collect();
        for y in 1..h-1{for x in 1..w-1{
            let p=y*w+x;let i=p*4;
            if [i+3,i-1,i+7,i-w*4+3,i+w*4+3].iter().any(|&j|data[j]!=255){continue;}
            let delta=k/100.0*(f64::from(luma[p])-(f64::from(luma[p-1])+f64::from(luma[p+1])+f64::from(luma[p-w])+f64::from(luma[p+w]))/4.0);
            for j in 0..3{data[i+j]=clamp_byte(f64::from(data[i+j])+delta);}
        }}
    }Ok(())
}
#[derive(Serialize)]
pub struct Suggestion{pub name:&'static str,pub hex:&'static str,pub score:f64}
fn features(rgb:[u8;3],linear:&[f64;256])->[f64;4]{
    let [r,g,b]=rgb.map(|c|linear[c as usize]);
    let l=(0.4122214708*r+0.5363325363*g+0.0514459929*b).cbrt();
    let m=(0.2119034982*r+0.6806995451*g+0.1073969566*b).cbrt();
    let s=(0.0883024619*r+0.2817188376*g+0.6299787005*b).cbrt();
    [0.2104542553*l+0.793617785*m-0.0040720468*s,1.9779984951*l-2.428592205*m+0.4505937099*s,0.0259040371*l+0.7827717662*m-0.808675766*s,0.2126*r+0.7152*g+0.0722*b]
}
pub fn recommend(data:&[u8])->Vec<Suggestion>{
    let linear=std::array::from_fn(|i|{let c=i as f64/255.0;if c<=0.04045{c/12.92}else{((c+0.055)/1.055).powf(2.4)}});
    let step=(data.len()/4).div_ceil(4096).max(1);
    let samples:Vec<_>=data.chunks_exact(4).step_by(step).filter(|p|p[3]>=240).map(|p|features([p[0],p[1],p[2]],&linear)).collect();
    if samples.is_empty(){return vec![];}
    let mut result=Vec::new();
    for (name,hex,rgb) in [
        ("黄","#ffff00",[255,255,0]),("シアン","#00ffff",[0,255,255]),("黄緑","#aaff00",[170,255,0]),
        ("緑","#00ff66",[0,255,102]),("橙","#ff9800",[255,152,0]),("赤","#ff3030",[255,48,48]),
        ("マゼンタ","#ff00ff",[255,0,255]),("青","#3060ff",[48,96,255]),("白","#ffffff",[255,255,255]),
        ("黒","#000000",[0,0,0]),("紫","#a050ff",[160,80,255]),("水色","#80d8ff",[128,216,255])
    ] {
        let c=features(rgb,&linear);
        let mut scores:Vec<_>=samples.iter().map(|s|{
            let contrast=(c[3].max(s[3])+0.05)/(c[3].min(s[3])+0.05);
            let delta=((c[0]-s[0]).powi(2)+(c[1]-s[1]).powi(2)+(c[2]-s[2]).powi(2)).sqrt();
            0.55*contrast.ln()/21_f64.ln()+0.45*(delta/0.65).min(1.0)
        }).collect();
        scores.sort_by(f64::total_cmp);
        let at=|p:f64|scores[((scores.len()-1) as f64*p).floor() as usize];
        result.push(Suggestion{name,hex,score:0.7*at(0.15)+0.3*at(0.5)});
    }
    result.sort_by(|a,b|b.score.total_cmp(&a.score));result.truncate(4);result
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn no_adjustment_preserves_pixels(){let mut d=vec![1,2,3,255];let old=d.clone();adjust(&mut d,1,1,0.,0.,0.,0.).unwrap();assert_eq!(d,old);}
    #[test]fn brightness_preserves_alpha(){let mut d=vec![100,100,100,128];adjust(&mut d,1,1,10.,0.,0.,0.).unwrap();assert_eq!(d,vec![126,126,126,128]);}
    #[test]fn transparent_pixels_no_suggestions(){assert!(recommend(&[1,2,3,0]).is_empty());}
}
