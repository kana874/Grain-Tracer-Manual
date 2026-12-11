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
/// Normalize and validate source-bound traces identically in all browser sessions.
pub fn validate_workspace_json(project:&str,fingerprint:&str,w:u32,h:u32)->Result<String,String>{
    use serde_json::Value;
    let p:Value=serde_json::from_str(project).map_err(|e|e.to_string())?;
    if p["format"]!="graintracer-manual"||p["formatVersion"]!=1||!p["strokes"].is_array(){return Err("未対応のJSON形式です".into());}
    if p["source"]["fingerprint"].as_str()!=Some(fingerprint)||p["source"]["width"].as_u64()!=Some(w as u64)||p["source"]["height"].as_u64()!=Some(h as u64){return Err("先に同じ元画像を開いてください".into());}
    let mut normalized=Vec::new();
    for v in p["strokes"].as_array().unwrap(){
        let mut v=v.clone();
        if !v["opacity"].as_f64().is_some_and(|v|v.is_finite()){if let Some(o)=v.as_object_mut(){o.insert("opacity".into(),Value::from(1.));}}
        let mut s:Stroke=serde_json::from_value(v).map_err(|_|"不正な描画データ")?;
        if s.color.len()!=7||!s.color.starts_with('#')||!s.color[1..].bytes().all(|b|b.is_ascii_hexdigit())||!(1. ..=100.).contains(&s.width)||s.points.len()<2||s.points.iter().any(|p|!p.x.is_finite()||!p.y.is_finite()||p.x<0.||p.y<0.||p.x>w as f64||p.y>h as f64){return Err("不正な描画データ".into());}
        s.opacity=s.opacity.clamp(0.,1.);normalized.push(s);
    }
    serde_json::to_string(&normalized).map_err(|e|e.to_string())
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
    #[wasm_bindgen]
    pub fn plan_components_with_progress(strokes:&str,w:u32,h:u32,callback:&js_sys::Function)->Result<String,JsValue>{
        let trace:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let marks=measure::plan_components_progress(&trace,w,h,|p|callback.call1(&JsValue::NULL,&JsValue::from_f64(p as f64/100.)).is_ok()).map_err(|e|JsValue::from_str(&e))?;
        serde_json::to_string(&marks.into_iter().map(|m|LegacyMark{x:m.x,y:m.y,kind:if m.edge{"edge"}else{"inside"}}).collect::<Vec<_>>()).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn workspace_validate(project:&str,fingerprint:&str,w:u32,h:u32)->Result<String,JsValue>{validate_workspace_json(project,fingerprint,w,h).map_err(|e|JsValue::from_str(&e))}
    #[wasm_bindgen]
    pub fn boundary_svg(strokes:&str,w:u32,h:u32)->Result<Vec<u8>,JsValue>{
        let s:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|JsValue::from_str(&e.to_string()))?;
        boundary_export::svg(&s,w,h).map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn boundary_png(rgba:&[u8],dw:u32,dh:u32,strokes:&str,w:u32,h:u32)->Result<Vec<u8>,JsValue>{
        if dw==0||dh==0||u64::from(dw)*u64::from(dh)>25_000_000{return Err(JsValue::from_str("PNG寸法上限"));}
        let s:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let im=image::RgbaImage::from_raw(dw,dh,rgba.to_vec()).ok_or_else(||JsValue::from_str("RGBAサイズ不正"))?;
        boundary_export::png(im,&s,w,h).map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn report_xlsx(rows:&str,jpg:&[u8],w:u32,h:u32,title:&str,existing:&[u8])->Result<Vec<u8>,JsValue>{
        let rows:Vec<Vec<String>>=serde_json::from_str(rows).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let r=if existing.is_empty(){xlsx_append::new_workbook(&rows,jpg,[w,h],title)}else{xlsx_append::append(existing,&rows,jpg,[w,h],title)};
        r.map_err(|e|JsValue::from_str(&e))
    }
    #[wasm_bindgen]
    pub fn intercept_report(rows:&str,overrides:&str,cal:&str,label:&str,gap:f64,w:u32,h:u32)->Result<String,JsValue>{
        let rows:Vec<measure::Intercept>=serde_json::from_str(rows).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let overrides:[Option<f64>;6]=serde_json::from_str(overrides).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let cal:Option<report::Calibration>=serde_json::from_str(cal).map_err(|e|JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&report::intercept_rows(&rows,overrides,cal,label,gap,[w,h])).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn plan_report(w:u32,h:u32,inside:u32,edge:u32,cal:&str,label:&str,origin:&str,verified:bool,dw:u32,dh:u32)->Result<String,JsValue>{
        let cal:Option<report::Calibration>=serde_json::from_str(cal).map_err(|e|JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&report::plan_rows(w,h,inside as usize,edge as usize,cal,label,origin,verified,[dw,dh])).map_err(|e|JsValue::from_str(&e.to_string()))
    }
    #[wasm_bindgen]
    pub fn mean_length(rows:&str)->Result<Option<f64>,JsValue>{
        #[derive(serde::Deserialize)]struct Row{used:f64,actual:f64,unresolved:bool}
        let r:Vec<Row>=serde_json::from_str(rows).map_err(|e|JsValue::from_str(&e.to_string()))?;
        let n=r.iter().map(|r|r.used).sum::<f64>();
        Ok((n>0.&&!r.iter().any(|r|r.unresolved)).then(||r.iter().map(|r|r.actual).sum::<f64>()/n))
    }
    #[wasm_bindgen]
    pub fn macro_m_intercept(um:f64)->Option<f64>{(um.is_finite()&&um>0.).then(||measure::macro_intercept(um))}
    // Build an endpoint index only when the immutable browser stroke list changes.
    #[wasm_bindgen]
    pub struct EndpointIndex { points:Vec<measure::Point> }
    #[wasm_bindgen]
    impl EndpointIndex {
        #[wasm_bindgen(constructor)]
        pub fn new(strokes:&str)->Result<EndpointIndex,JsValue>{
            let s:Vec<Stroke>=serde_json::from_str(strokes).map_err(|e|JsValue::from_str(&e.to_string()))?;
            let points=s.iter().flat_map(|line|line.points.first().into_iter().chain(line.points.last())).copied().collect();
            Ok(Self{points})
        }
        pub fn snap(&self,x:f64,y:f64,d:f64)->Result<String,JsValue>{
            let mut best=measure::Point{x,y};let mut d=d;
            for q in &self.points{let n=(q.x-x).hypot(q.y-y);if n<d{d=n;best=*q;}}
            serde_json::to_string(&best).map_err(|e|JsValue::from_str(&e.to_string()))
        }
    }

}

#[cfg(test)]mod workspace_validation_tests{use super::*;#[test]fn rejects_wrong_source_and_normalizes(){let p=r##"{"format":"graintracer-manual","formatVersion":1,"source":{"fingerprint":"x","width":100,"height":100},"strokes":[{"color":"#ff0000","width":2,"opacity":2,"points":[{"x":0,"y":0},{"x":1,"y":1}]}]}"##;assert!(validate_workspace_json(p,"y",100,100).is_err());let out:Vec<Stroke>=serde_json::from_str(&validate_workspace_json(p,"x",100,100).unwrap()).unwrap();assert_eq!(out[0].opacity,1.);}}
