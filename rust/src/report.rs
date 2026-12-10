use serde::{Deserialize,Serialize};
use serde_json::Value;
#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct Calibration {pub x:f64,pub y:f64}
#[derive(Serialize,Debug)]
pub struct PlanMetrics {
 pub inside:usize,pub edge:usize,pub effective:f64,pub area:f64,
 pub avg:Option<f64>,pub ecd:Option<f64>,pub density:Option<f64>,
 #[serde(rename="M")]pub m:Option<f64>,
}
pub fn plan_metrics(width:u32,height:u32,inside:usize,edge:usize,cal:Option<Calibration>)->PlanMetrics{
 let effective=inside as f64+edge as f64/2.0;
 let area=f64::from(width)*f64::from(height)*cal.map_or(1.0,|c|c.x*c.y);
 let avg=(effective>0.0).then(||area/effective);
 let ecd=avg.map(|a|(4.0*a/std::f64::consts::PI).sqrt());
 let density=if cal.is_some(){avg.filter(|a|*a>0.0).map(|a|1e6/a)}else{None};
 let m=density.filter(|d|d.is_finite()&&*d>0.0).map(|d|1.0+(d*25.4_f64.powi(2)).log2());
 PlanMetrics{inside,edge,effective,area,avg,ecd,density,m}
}
pub fn csv_text(rows:&[Vec<String>])->String {
 let mut out=String::from("\u{feff}");
 for row in rows{
  for (i,v) in row.iter().enumerate(){if i>0{out.push(',');}out.push('"');out.push_str(&v.replace('"',"\"\""));out.push('"');}
  out.push_str("\r\n");
 }
 out
}
pub fn csv_json(rows:&str)->Result<String,String>{
 let rows:Vec<Vec<Value>>=serde_json::from_str(rows).map_err(|e|e.to_string())?;
 let rows=rows.into_iter().map(|r|r.into_iter().map(|v|match v{Value::Null=>String::new(),Value::String(s)=>s,_=>v.to_string()}).collect::<Vec<_>>()).collect::<Vec<_>>();
 Ok(csv_text(&rows))
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn csv_quotes_and_unicode(){assert_eq!(csv_text(&[vec!["µm".into(),"a\"b".into()]]),"\u{feff}\"µm\",\"a\"\"b\"\r\n");}
 #[test]fn plan_area_and_weights(){let m=plan_metrics(100,100,2,2,Some(Calibration{x:0.5,y:0.5}));assert_eq!(m.effective,3.0);assert_eq!(m.area,2500.0);assert_eq!(m.density,Some(1200.0));}
}

/// Exact legacy CSV column order. Keep automatic counts separate from overrides.
pub fn intercept_rows(rows:&[crate::measure::Intercept],overrides:[Option<f64>;6],cal:Option<Calibration>,label:&str,gap:f64,jpg:[u32;2])->Vec<Vec<String>>{
 let unit=if cal.is_some(){"µm"}else{"px"};
 let headers=vec!["測定線".into(),format!("測定線実長 [{unit}]"),"採用交点数 [個]".into(),format!("平均粒径 [{unit}]"),"ASTM粒度番号参考値 [M]".into(),"測定線長さ [px]".into(),"自動交点数 [個]".into(),"測定線との重なり".into(),"X方向校正値 [µm/px]".into(),"Y方向校正値 [µm/px]".into(),"校正値の取得元".into(),"追加統合距離 [px]".into(),"統合交点数 [個]".into(),"重複判定方式".into(),"測定方式".into(),"出力画像幅 [px]".into(),"出力画像高さ [px]".into()];
 let opt=|v:Option<f64>|v.filter(|v|v.is_finite()).map(|v|v.to_string()).unwrap_or_default();
 let make=|name:&str,indices:&[usize]|{
  let length=indices.iter().map(|&i|rows[i].length*cal.map_or(1.,|c|if rows[i].vertical{c.y}else{c.x})).sum::<f64>();
  let count=indices.iter().map(|&i|overrides[i].unwrap_or(rows[i].count)).sum::<f64>();
  let mean=(count>0.&&!indices.iter().any(|&i|rows[i].overlap&&overrides[i].is_none())).then(||length/count);
  vec![name.into(),length.to_string(),count.to_string(),opt(mean),opt(mean.filter(|_|cal.is_some()).map(crate::measure::macro_intercept)),indices.iter().map(|&i|rows[i].length).sum::<f64>().to_string(),indices.iter().map(|&i|rows[i].count).sum::<f64>().to_string(),if indices.iter().any(|&i|rows[i].overlap){"あり".into()}else{"なし".into()},opt(cal.map(|c|c.x)),opt(cal.map(|c|c.y)),if cal.is_some(){label.into()}else{"未校正".into()},gap.to_string(),indices.iter().map(|&i|rows[i].merged).sum::<usize>().to_string(),"線幅による描画領域の統合".into(),"切片法".into(),jpg[0].to_string(),jpg[1].to_string()]
 };
 let mut out=vec![headers];if rows.len()!=6{return out;}
 for (i,r) in rows.iter().enumerate(){out.push(make(&r.name,&[i]));}
 out.push(make("横方向平均",&[0,1,2]));out.push(make("縦方向平均",&[3,4,5]));out.push(make("全体平均",&[0,1,2,3,4,5]));out
}
pub fn plan_rows(w:u32,h:u32,inside:usize,edge:usize,cal:Option<Calibration>,label:&str,origin:&str,verified:bool,jpg:[u32;2])->Vec<Vec<String>>{
 let unit=if cal.is_some(){"µm"}else{"px"};let m=plan_metrics(w,h,inside,edge,cal);
 let opt=|v:Option<f64>|v.filter(|v|v.is_finite()).map(|v|v.to_string()).unwrap_or_default();
 vec![vec!["測定範囲".into(),format!("測定面積 [{unit}²]"),"換算粒数 [個]".into(),format!("平均粒径 [{unit}]"),"ASTM粒度番号参考値 [M]".into(),format!("平均粒面積 [{unit}²]"),"粒数密度 [個/mm²]".into(),"内部粒数 [個]".into(),"端部粒数 [個]".into(),"X方向校正値 [µm/px]".into(),"Y方向校正値 [µm/px]".into(),"校正値の取得元".into(),"原画像幅 [px]".into(),"原画像高さ [px]".into(),"計数方法".into(),"目視確認状態".into(),"解析解像度 [px]".into(),"測定方式".into(),"出力画像幅 [px]".into(),"出力画像高さ [px]".into()],
 vec!["画像全体".into(),m.area.to_string(),m.effective.to_string(),opt(m.ecd),opt(m.m),opt(m.avg),opt(m.density),inside.to_string(),edge.to_string(),opt(cal.map(|c|c.x)),opt(cal.map(|c|c.y)),if cal.is_some(){label.into()}else{"未校正".into()},w.to_string(),h.to_string(),match origin{"auto"=>"自動検出","edited"=>"自動検出＋手動補正",_=>"手動計数"}.into(),if verified{"確認済み".into()}else{"未確認".into()},if origin=="manual"{String::new()}else{format!("{w}×{h}")},"求積法（内部1・端部0.5）".into(),jpg[0].to_string(),jpg[1].to_string()]]
}

#[cfg(test)]
mod report_rows_tests{
 use super::*;
 use crate::measure::{intercepts,Stroke,Point};
 #[test]fn legacy_columns_and_overrides(){
  let s=Stroke{points:vec![Point{x:50.,y:0.},Point{x:50.,y:100.}],width:2.,color:"#ff3030".into(),opacity:1.};
  let rows=intercepts(&[s],100,100,0.);
  let mut overrides=[None;6];overrides[0]=Some(2.);
  let r=intercept_rows(&rows,overrides,Some(Calibration{x:0.5,y:0.5}),"手動入力",0.,[100,100]);
  assert_eq!(r.len(),10);assert_eq!(r[0].len(),17);assert_eq!(r[1][2],"2");assert_eq!(r[1][3],"25");assert_eq!(r[1][6],"1");
  let p=plan_rows(100,100,2,2,Some(Calibration{x:0.5,y:0.5}),"手動入力","auto",true,[100,100]);
  assert_eq!(p[0].len(),20);assert_eq!(p[1][2],"3");assert_eq!(p[1][15],"確認済み");
 }
}
