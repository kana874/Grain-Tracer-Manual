mod measure;
use measure::{Point,Stroke,Mark,Intercept};
use eframe::egui::{self,Color32,Pos2,Rect,Vec2,Sense,TextureHandle};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::sync::mpsc::{self,Sender,Receiver};
use image::{DynamicImage,RgbaImage,Rgba};

#[derive(Clone,Serialize,Deserialize)]
struct Project {
    format:String, version:u32, name:String, hash:String, width:u32, height:u32,
    strokes:Vec<Stroke>, calibration:Option<[f64;2]>, tolerance:f64,
    marks:Vec<Mark>, overrides:[Option<f64>;6],
}
impl Project {
    fn new(name:String,hash:String,w:u32,h:u32)->Self{
        Self{format:"graintracer-rust".into(),version:1,name,hash,width:w,height:h,strokes:vec![],calibration:None,tolerance:0.,marks:vec![],overrides:[None;6]}
    }
    fn valid(&self)->bool{
        self.format=="graintracer-rust"&&self.version==1&&self.width>0&&self.height>0&&
        self.tolerance.is_finite()&&(0.0..=100.0).contains(&self.tolerance)&&
        self.calibration.map_or(true,|c|c.iter().all(|v|v.is_finite()&&*v>0.))&&
        self.overrides.iter().flatten().all(|v|v.is_finite()&&*v>=0.)&&
        self.strokes.iter().all(|s|s.width.is_finite()&&s.width>0.&&s.width<=100.&&s.opacity.is_finite()&&(0.0..=1.0).contains(&s.opacity)&&s.points.iter().all(|p|self.in_bounds(*p)))&&
        self.marks.iter().all(|m|self.in_bounds(Point{x:m.x,y:m.y}))
    }
    fn in_bounds(&self,p:Point)->bool{p.x.is_finite()&&p.y.is_finite()&&p.x>=0.&&p.y>=0.&&p.x<=f64::from(self.width)&&p.y<=f64::from(self.height)}
}
enum Message{ Open(String,Vec<u8>,bool), Notice(String) }
#[derive(Clone,Copy,PartialEq)]enum Tool{Polyline,Line,Erase,Pan,Inside,Edge,RemoveMark,Scale}
#[derive(Clone,Copy,PartialEq)]enum Tab{File,Draw,Scale,Intercept,Plan,Display}
struct App{
    p:Option<Project>, image:Option<DynamicImage>, texture:Option<TextureHandle>,
    tx:Sender<Message>,rx:Receiver<Message>, tab:Tab,tool:Tool,
    zoom:f32, offset:Vec2, fit:bool, draft:Vec<Point>, undo:Vec<(Project,Vec<Point>)>,redo:Vec<(Project,Vec<Point>)>,
    width:f64,color:Color32,opacity:f64,show_strokes:bool,show_intercepts:bool,show_marks:bool,
    cal:[f64;2],scale_length:f64,brightness:i32,contrast:f32,rows:Vec<Intercept>,status:String,
}
fn color(s:&str)->Color32{
    let n=u32::from_str_radix(s.trim_start_matches('#'),16).unwrap_or(0xff0000);
    Color32::from_rgb((n>>16) as u8,(n>>8) as u8,n as u8)
}
fn hex(c:Color32)->String{format!("#{:02x}{:02x}{:02x}",c.r(),c.g(),c.b())}
fn rgba(c:Color32,alpha:f64)->Color32{Color32::from_rgba_unmultiplied(c.r(),c.g(),c.b(),(alpha.clamp(0.,1.)*255.) as u8)}
fn distance(p:Point,a:Point,b:Point)->f64{
    let (dx,dy)=(b.x-a.x,b.y-a.y);let t=(((p.x-a.x)*dx+(p.y-a.y)*dy)/(dx*dx+dy*dy).max(1e-12)).clamp(0.,1.);
    (p.x-a.x-t*dx).hypot(p.y-a.y-t*dy)
}
impl App{
    fn new()->Self{
        let(tx,rx)=mpsc::channel();
        Self{p:None,image:None,texture:None,tx,rx,tab:Tab::File,tool:Tool::Polyline,zoom:1.,offset:Vec2::ZERO,fit:true,draft:vec![],undo:vec![],redo:vec![],width:2.,color:Color32::RED,opacity:1.,show_strokes:true,show_intercepts:true,show_marks:true,cal:[1.,1.],scale_length:100.,brightness:0,contrast:0.,rows:vec![],status:"Open a microscopy image".into()}
    }
    fn open(&self,ctx:&egui::Context,json:bool){
        let tx=self.tx.clone();let ctx=ctx.clone();
        #[cfg(not(target_arch="wasm32"))]
        std::thread::spawn(move||{
            let d=if json{rfd::FileDialog::new().add_filter("JSON",&["json"])}else{rfd::FileDialog::new().add_filter("Image",&["bmp","png","jpg","jpeg","tif","tiff","webp"])};
            if let Some(path)=d.pick_file(){
                let name=path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let result=std::fs::metadata(&path).and_then(|m|if m.len()>128*1024*1024{Err(std::io::Error::other("File exceeds 128 MiB alpha limit"))}else{std::fs::read(path)});
                let _=tx.send(match result{Ok(b)=>Message::Open(name,b,json),Err(e)=>Message::Notice(e.to_string())});ctx.request_repaint();
            }
        });
        #[cfg(target_arch="wasm32")]
        wasm_bindgen_futures::spawn_local(async move{
            let d=if json{rfd::AsyncFileDialog::new().add_filter("JSON",&["json"])}else{rfd::AsyncFileDialog::new().add_filter("Image",&["bmp","png","jpg","jpeg","tif","tiff","webp"])};
            if let Some(file)=d.pick_file().await{let name=file.file_name();let b=file.read().await;
                let _=tx.send(Message::Open(name,b,json));ctx.request_repaint();}
        });
    }
    fn save(&self,ctx:&egui::Context,name:String,bytes:Vec<u8>){
        let tx=self.tx.clone();let ctx=ctx.clone();
        #[cfg(not(target_arch="wasm32"))]
        std::thread::spawn(move||{
            if let Some(path)=rfd::FileDialog::new().set_file_name(&name).save_file(){
                let _=tx.send(Message::Notice(match std::fs::write(path,bytes){Ok(())=>"Saved".into(),Err(e)=>e.to_string()}));ctx.request_repaint();
            }
        });
        #[cfg(target_arch="wasm32")]
        wasm_bindgen_futures::spawn_local(async move{
            if let Some(file)=rfd::AsyncFileDialog::new().set_file_name(&name).save_file().await{
                let _=tx.send(Message::Notice(match file.write(&bytes).await{Ok(())=>"Save requested".into(),Err(e)=>e.to_string()}));ctx.request_repaint();
            }
        });
    }
    fn load(&mut self,ctx:&egui::Context,name:String,b:Vec<u8>,json:bool)->Result<(),String>{
        if b.len()>128*1024*1024{return Err("File exceeds 128 MiB alpha limit".into());}
        if json{
            let p:Project=serde_json::from_slice(&b).map_err(|e|e.to_string())?;
            let current=self.p.as_ref().ok_or("Open the matching image first")?;
            if !p.valid()||p.hash!=current.hash||p.width!=current.width||p.height!=current.height{return Err("Invalid project or image mismatch".into());}
            self.cal=p.calibration.unwrap_or([1.,1.]);self.p=Some(p);self.undo.clear();self.redo.clear();self.draft.clear();self.recalc();return Ok(());
        }
        let reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
        let(w,h)=reader.into_dimensions().map_err(|e|e.to_string())?;
        if w==0||h==0||u64::from(w)*u64::from(h)>24_000_000{return Err("Image exceeds 24 MP alpha full-decode limit; tiled reader not ported".into());}
        let mut reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
        let mut limits=image::Limits::default();limits.max_alloc=Some(256*1024*1024);reader.limits(limits);
        let im=reader.decode().map_err(|e|e.to_string())?;
        self.p=Some(Project::new(name,format!("{:x}",Sha256::digest(&b)),w,h));
        self.image=Some(im);self.cal=[1.,1.];self.undo.clear();self.redo.clear();self.draft.clear();self.rows.clear();self.fit=true;self.update_texture(ctx);self.recalc();Ok(())
    }
    fn update_texture(&mut self,ctx:&egui::Context){
        if let Some(im)=&self.image{
            let preview=im.thumbnail(2400,2400).brighten(self.brightness).adjust_contrast(self.contrast).to_rgba8();
            let c=egui::ColorImage::from_rgba_unmultiplied([preview.width() as usize,preview.height() as usize],preview.as_raw());
            self.texture=Some(ctx.load_texture("preview",c,egui::TextureOptions::LINEAR));
        }
    }
    fn checkpoint(&mut self){if let Some(p)=&self.p{self.undo.push((p.clone(),self.draft.clone()));if self.undo.len()>100{self.undo.remove(0);}self.redo.clear();}}
    fn history(&mut self,redo:bool){
        let (from,to)=if redo{(&mut self.redo,&mut self.undo)}else{(&mut self.undo,&mut self.redo)};
        if let Some((p,d))=from.pop(){if let Some(old)=self.p.replace(p){to.push((old,std::mem::replace(&mut self.draft,d)));}self.cal=self.p.as_ref().and_then(|p|p.calibration).unwrap_or([1.,1.]);self.recalc();}
    }
    fn invalidate(&mut self){if let Some(p)=&mut self.p{p.marks.clear();p.overrides=[None;6];}self.recalc();}
    fn recalc(&mut self){self.rows=self.p.as_ref().map(|p|measure::intercepts(&p.strokes,p.width,p.height,p.tolerance)).unwrap_or_default();}
    fn finish(&mut self){if self.draft.len()<2{return;}self.checkpoint();if let Some(p)=&mut self.p{p.strokes.push(Stroke{points:std::mem::take(&mut self.draft),width:self.width,color:hex(self.color),opacity:self.opacity});}self.invalidate();}
    fn actual_rows(&self)->Vec<Intercept>{
        let mut rows=self.rows.clone();if let Some(p)=&self.p{for (i,r) in rows.iter_mut().enumerate(){if let Some(n)=p.overrides[i]{r.count=n;r.overlap=false;}}}rows
    }
    fn auto_plan(&mut self){
        if let Some(p)=&self.p{match measure::plan_components(&p.strokes,p.width,p.height){
            Ok(m)=>{self.checkpoint();self.p.as_mut().unwrap().marks=m;self.status="Provisional count; visually verify boundaries".into();},
            Err(e)=>self.status=e,
        }}
    }
    fn click(&mut self,q:Point){
        if !self.p.as_ref().is_some_and(|p|p.in_bounds(q)){return;}
        match self.tool{
            Tool::Polyline|Tool::Line=>{self.checkpoint();self.draft.push(q);if self.tool==Tool::Line&&self.draft.len()==2{self.finish();}},
            Tool::Erase=>{let p=self.p.as_ref().unwrap();let hit=p.strokes.iter().rposition(|s|s.points.windows(2).any(|v|distance(q,v[0],v[1])<=s.width/2.+8./f64::from(self.zoom)));if let Some(i)=hit{self.checkpoint();self.p.as_mut().unwrap().strokes.remove(i);self.invalidate();}},
            Tool::Inside|Tool::Edge=>{self.checkpoint();self.p.as_mut().unwrap().marks.push(Mark{x:q.x,y:q.y,edge:self.tool==Tool::Edge});},
            Tool::RemoveMark=>{let hit=self.p.as_ref().unwrap().marks.iter().position(|m|(m.x-q.x).hypot(m.y-q.y)<10./f64::from(self.zoom));if let Some(i)=hit{self.checkpoint();self.p.as_mut().unwrap().marks.remove(i);}},
            Tool::Scale=>{self.draft.push(q);if self.draft.len()==2{let d=distance(self.draft[0],self.draft[1],self.draft[1]);if d>0.&&self.scale_length.is_finite()&&self.scale_length>0.{self.checkpoint();self.cal=[self.scale_length/d;2];self.p.as_mut().unwrap().calibration=Some(self.cal);}self.draft.clear();}},
            Tool::Pan=>{}
        }
    }
    fn results(&self,plan:bool)->Vec<Vec<String>>{
        let Some(p)=&self.p else{return vec![];};let cal=p.calibration.unwrap_or([1.,1.]);let unit=if p.calibration.is_some(){"µm"}else{"px"};
        let f=|v:Option<f64>|v.map(|x|x.to_string()).unwrap_or_default();
        if plan{
            let inside=p.marks.iter().filter(|m|!m.edge).count();let edge=p.marks.len()-inside;
            let n=inside as f64+0.5*edge as f64;let area=f64::from(p.width)*f64::from(p.height)*cal[0]*cal[1];
            let m=if p.calibration.is_some()&&n>0.{Some(1.+(n/area*1e6*25.4_f64.powi(2)).log2())}else{None};
            return vec![vec!["内側粒数".into(),"端部粒数".into(),"換算粒数".into(),format!("測定面積 [{unit}²]"),format!("平均粒径 [{unit}]"),"ASTM参考M".into(),"測定方式".into()],
            vec![inside.to_string(),edge.to_string(),n.to_string(),area.to_string(),f(measure::equivalent_diameter(p.width,p.height,&p.marks,cal)),f(m),"求積法（暫定）".into()]];
        }
        let rows=self.actual_rows();
        let mut out=vec![vec!["測定線".into(),format!("測定線実長 [{unit}]"),"採用交点数".into(),format!("平均粒径 [{unit}]"),"ASTM参考M".into(),"測定方式".into()]];
        for (name,group) in rows.iter().map(|r|(r.name.as_str(),std::slice::from_ref(r))).chain([("横方向平均",&rows[..3]),("縦方向平均",&rows[3..]),("全体平均",&rows[..])]){
            let len=group.iter().map(|r|r.length*cal[usize::from(r.vertical)]).sum::<f64>();
            let count=group.iter().map(|r|r.count).sum::<f64>();let mean=measure::mean_intercept(group,cal);
            out.push(vec![name.into(),len.to_string(),count.to_string(),f(mean),f(mean.filter(|_|p.calibration.is_some()).map(measure::macro_intercept)),"切片法".into()]);
        }out
    }
    fn annotated(&self,plan:bool)->Result<Vec<u8>,String>{
        let p=self.p.as_ref().ok_or("No image")?;let mut im=self.image.as_ref().ok_or("No image")?.thumbnail(4096,4096).to_rgba8();
        let (sx,sy)=(f64::from(im.width())/f64::from(p.width),f64::from(im.height())/f64::from(p.height));let scale=sx.min(sy);
        let xy=|q:Point|(q.x*sx,q.y*sy);
        for s in &p.strokes{let c=color(&s.color);for q in s.points.windows(2){line(&mut im,xy(q[0]),xy(q[1]),(s.width*scale).max(1.),[c.r(),c.g(),c.b(),255]);}}
        let size=(f64::from(im.width().max(im.height()))/1000.).max(1.);
        if plan{for m in &p.marks{disk(&mut im,m.x*sx,m.y*sy,4.*size,if m.edge{[255,180,0,255]}else{[0,255,80,255]});}}
        else{for r in &self.rows{
            let (a,b)=if r.vertical{((r.position*sx,0.),(r.position*sx,f64::from(p.height)*sy))}else{((0.,r.position*sy),(f64::from(p.width)*sx,r.position*sy))};
            line(&mut im,a,b,2.*size,[0,255,255,255]);for &h in &r.hits{let(x,y)=if r.vertical{(r.position*sx,h*sy)}else{(h*sx,r.position*sy)};disk(&mut im,x,y,4.*size,[255,255,0,255]);}
        }}
        let mut b=Vec::new();image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b,95).encode_image(&DynamicImage::ImageRgba8(im).to_rgb8()).map_err(|e|e.to_string())?;Ok(b)
    }
    fn export(&mut self,ctx:&egui::Context,kind:&str,plan:bool){
        let Some(p)=&self.p else{return;};
        let stem=p.name.rsplit_once('.').map_or(p.name.as_str(),|x|x.0).to_owned();
        if kind=="json"{match serde_json::to_vec_pretty(p){Ok(b)=>self.save(ctx,format!("{stem}.json"),b),Err(e)=>self.status=e.to_string()}return;}
        let rows=self.results(plan);
        let result:Result<Vec<u8>,String>=match kind{
            "csv"=>Ok(format!("\u{feff}{}\r\n",rows.iter().map(|r|r.iter().map(|s|format!("\"{}\"",s.replace('"',"\"\""))).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n")).into_bytes()),
            "jpg"=>self.annotated(plan),
            "xlsx"=>self.xlsx(&rows,plan,&stem),
            _=>Err("Unknown export".into()),
        };
        match result{Ok(b)=>self.save(ctx,format!("{stem}_測定結果.{kind}"),b),Err(e)=>self.status=e}
    }
    fn xlsx(&self,rows:&[Vec<String>],plan:bool,stem:&str)->Result<Vec<u8>,String>{
        use rust_xlsxwriter::{Workbook,Image};
        let mut book=Workbook::new();let ws=book.add_worksheet();
        ws.set_name("測定結果").map_err(|e|e.to_string())?;
        ws.write_string(0,0,stem).map_err(|e|e.to_string())?;
        for (i,row) in rows.iter().enumerate(){for (j,s) in row.iter().enumerate(){
            if i>0{if let Ok(v)=s.parse::<f64>(){if v.is_finite(){ws.write_number(i as u32+2,j as u16,v).map_err(|e|e.to_string())?;continue;}}}
            ws.write_string(i as u32+2,j as u16,s).map_err(|e|e.to_string())?;
        }}
        let jpg=self.annotated(plan)?;let im=Image::new_from_buffer(&jpg).map_err(|e|e.to_string())?.set_scale_to_size(530,530,true);
        ws.insert_image(rows.len() as u32+3,2,&im).map_err(|e|e.to_string())?;
        book.save_to_buffer().map_err(|e|e.to_string())
    }
}
fn disk(im:&mut RgbaImage,x:f64,y:f64,r:f64,c:[u8;4]){
    let lo_x=((x-r).floor() as i32).max(0);let hi_x=((x+r).ceil() as i32).min(im.width() as i32-1);
    let lo_y=((y-r).floor() as i32).max(0);let hi_y=((y+r).ceil() as i32).min(im.height() as i32-1);
    for yy in lo_y..=hi_y{for xx in lo_x..=hi_x{if (f64::from(xx)-x).powi(2)+(f64::from(yy)-y).powi(2)<=r*r{im.put_pixel(xx as u32,yy as u32,Rgba(c));}}}
}
fn line(im:&mut RgbaImage,a:(f64,f64),b:(f64,f64),width:f64,c:[u8;4]){
    let n=((b.0-a.0).hypot(b.1-a.1).ceil() as usize).max(1);for i in 0..=n{let t=i as f64/n as f64;disk(im,a.0+(b.0-a.0)*t,a.1+(b.1-a.1)*t,width/2.,c);}
}
impl eframe::App for App{
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
        while let Ok(m)=self.rx.try_recv(){match m{Message::Open(n,b,j)=>self.status=match self.load(ctx,n,b,j){Ok(())=>"Loaded".into(),Err(e)=>e},Message::Notice(s)=>self.status=s}}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Z)){self.history(false);}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Y)){self.history(true);}
        if ctx.input(|i|i.key_pressed(egui::Key::Escape)){self.draft.clear();}
        if ctx.input(|i|i.key_pressed(egui::Key::Enter))&&self.tool==Tool::Polyline{self.finish();}
        egui::TopBottomPanel::top("ribbon").show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{for(t,n)in[(Tab::File,"File"),(Tab::Draw,"Draw / edit"),(Tab::Scale,"Scale"),(Tab::Intercept,"Intercept"),(Tab::Plan,"Planimetric"),(Tab::Display,"Display")]{ui.selectable_value(&mut self.tab,t,n);}if ui.button("Undo").clicked(){self.history(false);}if ui.button("Redo").clicked(){self.history(true);}});
            ui.separator();
            match self.tab{
                Tab::File=>{ui.horizontal_wrapped(|ui|{if ui.button("Open image").clicked(){self.open(ctx,false);}if ui.button("Open project").clicked(){self.open(ctx,true);}if ui.button("Save JSON").clicked(){self.export(ctx,"json",false);}ui.label("Alpha: BMP/PNG/JPEG/TIFF/WebP, max 24 MP; VSI not yet supported.");});},
                Tab::Draw=>{ui.horizontal_wrapped(|ui|{for(t,n)in[(Tool::Polyline,"Polyline"),(Tool::Line,"Line"),(Tool::Erase,"Erase"),(Tool::Pan,"Pan")]{if ui.selectable_value(&mut self.tool,t,n).clicked(){self.draft.clear();}}ui.add(egui::Slider::new(&mut self.width,1.0..=100.).text("Width px"));ui.color_edit_button_srgba(&mut self.color);ui.add(egui::Slider::new(&mut self.opacity,0.0..=1.).text("Opacity"));if ui.button("Finish").clicked(){self.finish();}});},
                Tab::Scale=>{ui.horizontal_wrapped(|ui|{
                    ui.label("µm/px X/Y");ui.add(egui::DragValue::new(&mut self.cal[0]).speed(0.001));ui.add(egui::DragValue::new(&mut self.cal[1]).speed(0.001));
                    if ui.button("Apply").clicked()&&self.cal.iter().all(|v|v.is_finite()&&*v>0.){self.checkpoint();if let Some(p)=&mut self.p{p.calibration=Some(self.cal);}}
                    if ui.button("Clear").clicked(){self.checkpoint();if let Some(p)=&mut self.p{p.calibration=None;}}
                    ui.label("Scale bar µm");ui.add(egui::DragValue::new(&mut self.scale_length));if ui.button("Pick 2 points").clicked(){self.tool=Tool::Scale;self.draft.clear();}
                });},
                Tab::Intercept=>{ui.horizontal_wrapped(|ui|{
                    ui.checkbox(&mut self.show_intercepts,"Show H/V");let mut tol=self.p.as_ref().map_or(0.,|p|p.tolerance);
                    if ui.add(egui::DragValue::new(&mut tol).range(0.0..=100.).prefix("Merge px ")).changed(){if let Some(p)=&mut self.p{p.tolerance=tol;p.overrides=[None;6];}self.recalc();}
                    for k in ["csv","jpg","xlsx"]{if ui.button(k.to_uppercase()).clicked(){self.export(ctx,k,false);}}
                });
                let rows=self.actual_rows();let cal=self.p.as_ref().and_then(|p|p.calibration).unwrap_or([1.,1.]);
                ui.horizontal_wrapped(|ui|{for(i,r)in rows.iter().enumerate(){ui.label(format!("{}: {}{}",r.name,r.count,if r.overlap{" overlap"}else{""}));let mut n=r.count;if ui.add(egui::DragValue::new(&mut n).range(0.0..=1e9).speed(0.5)).changed(){if let Some(p)=&mut self.p{p.overrides[i]=Some(n);}}}
                    if ui.button("Reset corrections").clicked(){if let Some(p)=&mut self.p{p.overrides=[None;6];}}
                    ui.label(format!("Mean: {}",measure::mean_intercept(&rows,cal).map(|v|format!("{v:.2}")).unwrap_or("—".into())));
                });},
                Tab::Plan=>{ui.horizontal_wrapped(|ui|{if ui.button("Auto count (provisional)").clicked(){self.auto_plan();}for(t,n)in[(Tool::Inside,"Inside +1"),(Tool::Edge,"Edge +0.5"),(Tool::RemoveMark,"Remove marker")]{ui.selectable_value(&mut self.tool,t,n);}ui.checkbox(&mut self.show_marks,"Show markers");for k in ["csv","jpg","xlsx"]{if ui.button(k.to_uppercase()).clicked(){self.export(ctx,k,true);}}if let Some(p)=&self.p{ui.label(format!("{} inside / {} edge",p.marks.iter().filter(|m|!m.edge).count(),p.marks.iter().filter(|m|m.edge).count()));}});},
                Tab::Display=>{ui.horizontal_wrapped(|ui|{if ui.button("Fit").clicked(){self.fit=true;}ui.checkbox(&mut self.show_strokes,"Show strokes (hold H to hide)");let b=ui.add(egui::Slider::new(&mut self.brightness,-100..=100).text("Brightness")).changed();let c=ui.add(egui::Slider::new(&mut self.contrast,-50.0..=50.).text("Contrast")).changed();if b||c{self.update_texture(ctx);}});}
            }
        });
        egui::TopBottomPanel::bottom("status").show(ctx,|ui|{ui.label(&self.status);if let Some(p)=&self.p{ui.label(format!("{} × {} px | {} strokes | {:.0}% | {}",p.width,p.height,p.strokes.len(),self.zoom*100.,if p.calibration.is_some(){"Calibrated"}else{"UNCALIBRATED (px)"}));}});
        egui::CentralPanel::default().show(ctx,|ui|{
            let (rect,response)=ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.)),Sense::click_and_drag());
            let Some(p)=&self.p else{return;};let (w,h)=(p.width as f32,p.height as f32);
            if self.fit{self.zoom=(rect.width()/w).min(rect.height()/h)*0.96;self.offset=rect.size()/2.-Vec2::new(w,h)*self.zoom/2.;self.fit=false;}
            if response.hovered(){let scroll=ctx.input(|i|i.smooth_scroll_delta.y);if scroll!=0.{let old=self.zoom;self.zoom=(self.zoom*(scroll*0.002).exp()).clamp(0.0001,32.);if let Some(pos)=ctx.input(|i|i.pointer.hover_pos()){let local=pos-rect.min;self.offset=local-(local-self.offset)*(self.zoom/old);}}}
            if response.dragged_by(egui::PointerButton::Middle)||(self.tool==Tool::Pan&&response.dragged_by(egui::PointerButton::Primary)){self.offset+=ctx.input(|i|i.pointer.delta());}
            let origin=rect.min+self.offset;let zoom=self.zoom;let screen=|p:Point|origin+Vec2::new(p.x as f32,p.y as f32)*zoom;
            let world=|p:Pos2|{let v=(p-origin)/zoom;Point{x:f64::from(v.x),y:f64::from(v.y)}};
            let ir=Rect::from_min_size(origin,Vec2::new(w,h)*zoom);let painter=ui.painter().with_clip_rect(rect.intersect(ir));
            if let Some(t)=&self.texture{painter.image(t.id(),ir,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);}
            if self.show_strokes&&!ctx.input(|i|i.key_down(egui::Key::H)){
                for s in &p.strokes{let pen=egui::Stroke::new((s.width as f32*zoom).max(0.5),rgba(color(&s.color),s.opacity));for q in s.points.windows(2){let(a,b)=(screen(q[0]),screen(q[1]));if Rect::from_two_pos(a,b).expand(pen.width).intersects(rect){painter.line_segment([a,b],pen);}}}
            }
            for q in self.draft.windows(2){painter.line_segment([screen(q[0]),screen(q[1])],egui::Stroke::new(2.0_f32,self.color));}
            if let Some(last)=self.draft.last(){if let Some(pos)=response.hover_pos(){painter.line_segment([screen(*last),pos],egui::Stroke::new(1.0_f32,self.color));}}
            if self.show_intercepts{for r in &self.rows{let(a,b)=if r.vertical{(Point{x:r.position,y:0.},Point{x:r.position,y:f64::from(p.height)})}else{(Point{x:0.,y:r.position},Point{x:f64::from(p.width),y:r.position})};painter.line_segment([screen(a),screen(b)],egui::Stroke::new(1.5_f32,Color32::CYAN));for &h in &r.hits{let q=if r.vertical{Point{x:r.position,y:h}}else{Point{x:h,y:r.position}};painter.circle_filled(screen(q),3.,Color32::YELLOW);}}}
            if self.show_marks{for m in &p.marks{painter.circle_filled(screen(Point{x:m.x,y:m.y}),4.,if m.edge{Color32::GOLD}else{Color32::GREEN});}}
            if response.clicked_by(egui::PointerButton::Primary){if let Some(pos)=response.interact_pointer_pos(){self.click(world(pos));}}
            if response.clicked_by(egui::PointerButton::Secondary)&&self.tool==Tool::Polyline{self.finish();}
        });
    }
}
#[cfg(not(target_arch="wasm32"))]
fn main()->eframe::Result<()>{
    eframe::run_native("GrainTracer Rust alpha",eframe::NativeOptions::default(),Box::new(|_|Ok(Box::new(App::new()))))
}
#[cfg(target_arch="wasm32")]
fn main(){
    use wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async{
        let doc=web_sys::window().unwrap().document().unwrap();
        let canvas=doc.get_element_by_id("grain_canvas").unwrap().dyn_into::<web_sys::HtmlCanvasElement>().unwrap();
        eframe::WebRunner::new().start(canvas,eframe::WebOptions::default(),Box::new(|_|Ok(Box::new(App::new())))).await.expect("web startup failed");
    });
}
