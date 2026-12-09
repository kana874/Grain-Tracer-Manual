mod measure;
mod pixels;
use measure::{Stroke,Point};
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
    pub fn segment_distance(px:f64,py:f64,ax:f64,ay:f64,bx:f64,by:f64)->f64{
        let(dx,dy)=(bx-ax,by-ay);
        let l=dx*dx+dy*dy;
        let t=(((px-ax)*dx+(py-ay)*dy)/if l==0.0{1.0}else{l}).clamp(0.0,1.0);
        (px-ax-t*dx).hypot(py-ay-t*dy)
    }
}
