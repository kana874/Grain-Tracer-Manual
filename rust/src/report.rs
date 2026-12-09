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
