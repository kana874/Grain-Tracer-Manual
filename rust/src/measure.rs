use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point { pub x: f64, pub y: f64 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub points: Vec<Point>, pub width: f64, pub color: String,
    #[serde(default = "one")] pub opacity: f64,
}
fn one() -> f64 { 1.0 }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Intercept {
    pub name: String, pub vertical: bool, pub position: f64, pub length: f64,
    pub hits: Vec<f64>, pub count: f64, pub merged: usize, pub overlap: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark { pub x: f64, pub y: f64, pub edge: bool }

/// Intersection of a horizontal test line with a round-ended stroke capsule.
/// Port of src/app.js strokeInterval, in original-image coordinates.
pub fn stroke_interval(x0:f64,d0:f64,x1:f64,d1:f64,r:f64,length:f64)->Option<(f64,f64)> {
    let eps=1e-9;
    if d0.min(d1)>r+eps || d0.max(d1)< -r-eps { return None; }
    let (mut low,mut high)=(f64::INFINITY,f64::NEG_INFINITY);
    let mut add=|lo:f64,hi:f64| { if lo<=hi+eps { low=low.min(lo); high=high.max(hi); } };
    for (x,d) in [(x0,d0),(x1,d1)] {
        if d.abs()<=r+eps { let w=(r*r-d*d).max(0.0).sqrt(); add(x-w,x+w); }
    }
    let (dx,dy)=(x1-x0,d1-d0); let l2=dx*dx+dy*dy;
    if l2>eps*eps {
        let (mut lo,mut hi,mut ok)=(f64::NEG_INFINITY,f64::INFINITY,true);
        let mut restrict=|a:f64,b:f64,min:f64,max:f64| {
            if a.abs()<eps { if b<min-eps || b>max+eps { ok=false; } }
            else { let u=(min-b)/a; let v=(max-b)/a; lo=lo.max(u.min(v)); hi=hi.min(u.max(v)); }
        };
        restrict(dx,-dy*d0,0.0,l2);
        let extent=r*l2.sqrt(); restrict(-dy,-dx*d0,-extent,extent);
        if ok && lo<=hi+eps { add(x0+lo,x0+hi); }
    }
    low=low.max(0.0); high=high.min(length);
    (low<=high+eps).then_some((low,high))
}
pub fn intercepts(strokes:&[Stroke],width:u32,height:u32,tolerance:f64)->Vec<Intercept> {
    let eps=1e-6; let gap=if tolerance.is_finite(){tolerance.max(0.0)}else{0.0};
    (0..6).map(|i| {
        let vertical=i>=3;
        let position=f64::from(if vertical{width}else{height})*((i%3+1) as f64)/4.0;
        let length=f64::from(if vertical{height}else{width});
        let coords=|p:Point| if vertical {(p.y,p.x-position)}else{(p.x,p.y-position)};
        let mut bands=Vec::new(); let mut overlap=false; let mut raw=0usize;
        for s in strokes {
            let r=if s.width.is_finite()&&s.width>0.0{s.width/2.0}else{0.0};
            for p in s.points.windows(2) {
                let (a,da)=coords(p[0]); let (b,db)=coords(p[1]);
                if da.min(db)>r+eps||da.max(db)< -r-eps {continue;}
                let both=da.abs()<=eps&&db.abs()<=eps;
                if both&&(a-b).abs()>eps {overlap=true;}
                let mut hit=None;
                if !(both||(da>eps&&db>eps)||(da< -eps&&db< -eps)) {
                    let t=if da.abs()<=eps{0.0}else if db.abs()<=eps{1.0}else{da/(da-db)};
                    let q=a+(b-a)*t;
                    if (0.0..=1.0).contains(&t)&&q>=-eps&&q<=length+eps {hit=Some(q.clamp(0.0,length));raw+=1;}
                }
                if let Some((lo,hi))=stroke_interval(a,da,b,db,r,length){bands.push((lo,hi,hit));}
                else if let Some(q)=hit {bands.push((q,q,hit));}
            }
        }
        bands.sort_by(|a,b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut groups:Vec<(f64,Vec<f64>)>=Vec::new();
        for (lo,hi,hit) in bands {
            if groups.last().map_or(true,|g|lo>g.0+gap+eps){groups.push((hi,Vec::new()));}
            let g=groups.last_mut().unwrap(); g.0=g.0.max(hi);
            if let Some(q)=hit {g.1.push(q);}
        }
        let mut hits=Vec::new();let mut count=0.0;
        for (_,g) in groups {
            if g.is_empty(){continue;}
            let interior=g.iter().any(|&q|q>eps&&q<length-eps);
            count+=if interior{1.0}else{0.5};
            hits.push(if interior{g.iter().sum::<f64>()/g.len() as f64}else if g.iter().any(|&q|q<=eps){0.0}else{length});
        }
        Intercept{name:format!("{}{}",if vertical{"V"}else{"H"},i%3+1),vertical,position,length,merged:raw.saturating_sub(hits.len()),hits,count,overlap}
    }).collect()
}
#[derive(Clone,Copy)]
struct Segment {a:Point,b:Point,r:f64,first:u32,last:u32}
#[derive(Clone,Copy)]
struct Label {parent:usize,area:u64,edge:bool,span:u32,x:f64,y:f64}
#[derive(Clone,Copy)]
struct Run {lo:u32,hi:u32,label:usize}
fn root(labels:&mut [Label],a:usize)->usize {
    let mut r=a; while labels[r].parent!=r {r=labels[r].parent;}
    let mut p=a;while labels[p].parent!=p {let n=labels[p].parent;labels[p].parent=r;p=n;}r
}
fn prefer(a:Label,b:Label,h:u32)->bool {a.span>b.span || (a.span==b.span&&(a.y-f64::from(h)/2.0).abs()<(b.y-f64::from(h)/2.0).abs())}
fn join(labels:&mut [Label],a:usize,b:usize,h:u32)->usize {
    let(mut a,mut b)=(root(labels,a),root(labels,b)); if a==b{return a;}
    if labels[a].area<labels[b].area {std::mem::swap(&mut a,&mut b);}
    let other=labels[b];labels[b].parent=a;labels[a].area+=other.area;labels[a].edge|=other.edge;
    if prefer(other,labels[a],h){labels[a].span=other.span;labels[a].x=other.x;labels[a].y=other.y;}a
}
/// Full-image scanline connected components, no width*height label buffer.
/// Retains the legacy limits and 4-connectivity.
pub fn plan_components(strokes:&[Stroke],w:u32,h:u32)->Result<Vec<Mark>,String> {
    plan_components_progress(strokes,w,h,|_|true)
}
pub fn plan_components_progress(strokes:&[Stroke],w:u32,h:u32,mut progress:impl FnMut(u32)->bool)->Result<Vec<Mark>,String>{
    if !progress(0){return Err("求積法をキャンセルしました".into());}
    if w==0||h==0||w>100_000||h>100_000{return Err("画像寸法上限".into());}
    let eps=1e-9;
    let mut segments=Vec::new();
    for s in strokes {
        let r=if s.width.is_finite()&&s.width>0.0{s.width/2.0}else{0.5};
        for p in s.points.windows(2) {
            let (a,b)=(p[0],p[1]);
            let first=(a.y.min(b.y)-r-0.5-eps).ceil().max(0.0);
            let last=(a.y.max(b.y)+r-0.5+eps).floor().min(f64::from(h-1));
            if first<=last {segments.push(Segment{a,b,r,first:first as u32,last:last as u32});}
        }
    }
    segments.sort_by_key(|s|s.first);
    let mut active:Vec<Segment>=Vec::new();let mut next=0;let mut work=0u64;
    let mut prev:Vec<Run>=Vec::new();let mut labels:Vec<Label>=Vec::new();
    let mut blocked:Vec<(u32,u32)>=Vec::new();let mut occupied:Vec<(u32,u32)>=Vec::new();
    let mut previous=0;
    for y in 0..h {
        let percent=(u64::from(y)*100/u64::from(h)) as u32;
        if percent!=previous{previous=percent;if !progress(percent){return Err("求積法をキャンセルしました".into());}}
        active.retain(|s|s.last>=y);
        while next<segments.len()&&segments[next].first<=y {active.push(segments[next]);next+=1;}
        work+=active.len() as u64;if work>50_000_000{return Err("走査量上限".into());}
        blocked.clear();occupied.clear();
        for s in &active {
            if let Some((lo,hi))=stroke_interval(s.a.x,s.a.y-f64::from(y)-0.5,s.b.x,s.b.y-f64::from(y)-0.5,s.r,f64::from(w)){
                let lo=(lo+eps).floor().clamp(0.0,f64::from(w-1)) as u32;
                let hi=((hi-eps).ceil()-1.0).clamp(0.0,f64::from(w-1)) as u32;
                blocked.push((lo,hi.max(lo)));
            }
        }
        blocked.sort_unstable();
        for &(lo,hi) in &blocked {
            if let Some(a)=occupied.last_mut(){if lo<=a.1+1{a.1=a.1.max(hi);continue;}}
            occupied.push((lo,hi));
        }
        let mut curr=Vec::new();let mut pi=0;
        let mut free=|lo:u32,hi:u32|->Result<(),String>{
            if lo>hi{return Ok(());}
            while pi<prev.len()&&prev[pi].hi<lo{pi+=1;}
            let mut label=None;let mut k=pi;
            while k<prev.len()&&prev[k].lo<=hi{
                label=Some(match label {Some(a)=>join(&mut labels,a,prev[k].label,h),None=>root(&mut labels,prev[k].label)});k+=1;
            }
            let l=match label{Some(a)=>root(&mut labels,a),None=>{
                if labels.len()>=1_000_000{return Err("領域数上限".into());}
                let i=labels.len();labels.push(Label{parent:i,area:0,edge:false,span:0,x:0.0,y:0.0});i
            }};
            let span=hi-lo+1;
            let point=Label{parent:l,area:0,edge:false,span,x:(f64::from(lo)+f64::from(hi)+1.0)/2.0,y:f64::from(y)+0.5};
            labels[l].area+=u64::from(span);labels[l].edge|=lo==0||hi==w-1||y==0||y==h-1;
            if prefer(point,labels[l],h){labels[l].span=span;labels[l].x=point.x;labels[l].y=point.y;}
            curr.push(Run{lo,hi,label:l});Ok(())
        };
        let mut start=0;
        for &(lo,hi) in &occupied {if start<lo{free(start,lo-1)?;}start=hi+1;}
        if start<w{free(start,w-1)?;}
        prev=curr;
    }
    if !progress(100){return Err("求積法をキャンセルしました".into());}
    Ok(labels.iter().enumerate().filter(|(i,a)|a.parent==*i&&a.area>0).map(|(_,a)|Mark{x:a.x,y:a.y,edge:a.edge}).collect())
}
pub fn mean_intercept(rows:&[Intercept],cal:[f64;2])->Option<f64>{
    let count: f64=rows.iter().map(|r|r.count).sum();
    if count<=0.0||rows.iter().any(|r|r.overlap){None}else{Some(rows.iter().map(|r|r.length*cal[usize::from(r.vertical)]).sum::<f64>()/count)}
}
pub fn macro_intercept(um:f64)->f64 {2.0*(32000.0/um).log2()}
pub fn equivalent_diameter(w:u32,h:u32,marks:&[Mark],cal:[f64;2])->Option<f64>{
    let n:f64=marks.iter().map(|m|if m.edge{0.5}else{1.0}).sum();
    (n>0.0).then(||(4.0*f64::from(w)*f64::from(h)*cal[0]*cal[1]/(std::f64::consts::PI*n)).sqrt())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn stroke(points:&[(f64,f64)],width:f64)->Stroke{Stroke{points:points.iter().map(|&(x,y)|Point{x,y}).collect(),width,color:"#ff0000".into(),opacity:1.0}}
    #[test] fn identical_strokes_merge(){let s=stroke(&[(50.,0.),(50.,100.)],2.);let rows=intercepts(&[s.clone(),s],100,100,0.);assert_eq!(rows[0].count,1.);assert_eq!(rows[0].merged,1);assert!(rows[4].overlap);}
    #[test] fn boundary_half_weight(){let rows=intercepts(&[stroke(&[(0.,0.),(0.,100.)],1.)],100,100,0.);assert_eq!(rows[0].count,0.5);}
    #[test] fn full_image_closed_square(){let marks=plan_components(&[stroke(&[(20.,20.),(80.,20.),(80.,80.),(20.,80.),(20.,20.)],2.)],100,100).unwrap();assert_eq!(marks.iter().filter(|m|!m.edge).count(),1);assert_eq!(marks.iter().filter(|m|m.edge).count(),1);}
    #[test] fn empty_image_is_edge(){let m=plan_components(&[],100,100).unwrap();assert_eq!(m.len(),1);assert!(m[0].edge);}
    #[test] fn weighted_mean(){let rows=intercepts(&[stroke(&[(50.,0.),(50.,100.)],1.)],100,100,0.);assert_eq!(mean_intercept(&rows[..3],[0.5,0.5]),Some(50.));}
}

#[cfg(test)]mod progress_tests{use super::*;#[test]fn progress_and_cancel(){let mut seen=vec![];let r=plan_components_progress(&[],100,100,|p|{seen.push(p);p<30});assert!(r.is_err());assert_eq!(seen.last(),Some(&30));let mut last=0;assert!(plan_components_progress(&[],100,100,|p|{last=p;true}).is_ok());assert_eq!(last,100);}}
