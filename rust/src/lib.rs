pub mod measure;
pub mod pixels;
pub mod bitmap;
pub mod report;
pub mod boundary_export;
pub mod workspace;
pub mod xlsx_append;
#[cfg(not(target_arch="wasm32"))]
pub mod native_image;
#[cfg(not(target_arch="wasm32"))]
pub mod native_vsi;
#[cfg(not(target_arch="wasm32"))]
pub mod native_tiff;
use measure::Stroke;
use serde::Serialize;

#[derive(Serialize)]
struct LegacyMark {x:f64,y:f64,kind:&'static str}

pub fn intercept_json(strokes:&str,w:u32,h:u32,gap:f64)->Result<String,String>{
    let strokes:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|e.to_string())?;
    serde_json::to_string(&measure::intercepts(&strokes,w,h,gap)).map_err(|e|e.to_string())
}
pub fn plan_json(strokes:&str,w:u32,h:u32)->Result<String,String>{
    let strokes:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|e.to_string())?;
    let marks=measure::plan_components(&strokes,w,h)?;
    serde_json::to_string(&marks.into_iter().map(|m|LegacyMark{x:m.x,y:m.y,kind:if m.edge{"edge"}else{"inside"}}).collect::<Vec<_>>()).map_err(|e|e.to_string())
}
#[cfg(target_arch="wasm32")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    pub fn measure_intersections(strokes:&str,w:u32,h:u32,gap:f64)->Result<String,JsValue>{
        intercept_json(strokes,w,h,gap).map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn plan_components(strokes:&str,w:u32,h:u32)->Result<String,JsValue>{
        plan_json(strokes,w,h).map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn adjust_pixels(data:&mut [u8],w:u32,h:u32,b:f64,c:f64,s:f64,k:f64)->Result<(),JsValue>{
        pixels::adjust(data,w,h,b,c,s,k).map_err(JsValue::from_str)
    }
    #[wasm_bindgen]
    pub fn recommend_colors(data:&[u8])->Result<String,JsValue>{
        serde_json::to_string(&pixels::recommend(data)).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn parse_bmp_header(bytes:&[u8],size:f64)->Result<String,JsValue>{
        if !size.is_finite()||size<0.0||size>9007199254740991.0{return Err(JsValue::from_str("BMPファイルサイズ不正"));}
        let h=bitmap::bmp_header(bytes,size as u64).map_err(|e|JsValue::from_str(&e))?;
        serde_json::to_string(&h).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn sample_image_row(src:&[u8],dst:&mut [u8],width:u32,channels:u32,format:u32)->Result<(),JsValue>{
        bitmap::sample_row(src,dst,width,channels,format).map_err(JsValue::from_str)
    }
    #[wasm_bindgen]
    pub fn plan_metrics(w:u32,h:u32,inside:u32,edge:u32,x:f64,y:f64,calibrated:bool)->Result<String,JsValue>{
        let cal=if calibrated{Some(report::Calibration{x,y})}else{None};
        serde_json::to_string(&report::plan_metrics(w,h,inside as usize,edge as usize,cal)).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn csv_text(rows:&str)->Result<String,JsValue>{
        report::csv_json(rows).map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn sha256_parts(meta:&[u8],first:&[u8],middle:&[u8],tail:&[u8])->String{
        use sha2::{Digest,Sha256};
        let mut h=Sha256::new();for p in [meta,first,middle,tail]{h.update(p);}format!("{:x}",h.finalize())
    }
    #[wasm_bindgen]
    pub fn segment_distance(px:f64,py:f64,ax:f64,ay:f64,bx:f64,by:f64)->f64{
        let(dx,dy)=(bx-ax,by-ay);
        let l=dx*dx+dy*dy;
        let t=(((px-ax)*dx+(py-ay)*dy)/if l==0.0{1.0}else{l}).clamp(0.0,1.0);
        (px-ax-t*dx).hypot(py-ay-t*dy)
    }
}
