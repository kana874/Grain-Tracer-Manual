#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
use graintracer_rust::{measure,pixels,report,workspace};
use serde_json::{json,Value};
use measure::{Point,Stroke,Mark,Intercept};
use eframe::egui::{self,Color32,Pos2,Rect,Vec2,Sense,TextureHandle};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering},mpsc::{self,Sender,Receiver}};
use image::{DynamicImage,RgbaImage,Rgba};

#[derive(Clone,Serialize,Deserialize)]
struct Project {
    format:String, version:u32, name:String, hash:String, width:u32, height:u32,
    strokes:Arc<Vec<Stroke>>, calibration:Option<[f64;2]>, tolerance:f64,
    marks:Arc<Vec<Mark>>, overrides:[Option<f64>;6],
    #[serde(default)] source:Value, #[serde(default)] cal_label:String,
    #[serde(default)] plan_stale:bool, #[serde(default)] plan_origin:String, #[serde(default)] plan_verified_saved:bool,
}
impl Project {
    fn new(name:String,hash:String,w:u32,h:u32)->Self{
        Self{format:"graintracer-rust".into(),version:1,name,hash,width:w,height:h,strokes:Arc::new(vec![]),calibration:None,tolerance:0.,marks:Arc::new(vec![]),overrides:[None;6],source:Value::Null,cal_label:String::new(),plan_stale:false,plan_origin:"manual".into(),plan_verified_saved:false}
    }
    fn valid(&self)->bool{
        self.format=="graintracer-rust"&&self.version==1&&self.width>0&&self.height>0&&
        self.tolerance.is_finite()&&(0.0..=100.0).contains(&self.tolerance)&&
        self.calibration.map_or(true,|c|c.iter().all(|v|v.is_finite()&&*v>0.))&&
        self.overrides.iter().flatten().all(|v|v.is_finite()&&*v>=0.)&&
        self.strokes.iter().all(|s|s.points.len()>=2&&s.color.len()==7&&s.color.starts_with('#')&&s.color[1..].bytes().all(|b|b.is_ascii_hexdigit())&&s.width.is_finite()&&s.width>=1.&&s.width<=100.&&s.opacity.is_finite()&&(0.0..=1.0).contains(&s.opacity)&&s.points.iter().all(|p|self.in_bounds(*p)))&&
        self.marks.iter().all(|m|self.in_bounds(Point{x:m.x,y:m.y}))
    }
    fn in_bounds(&self,p:Point)->bool{p.x.is_finite()&&p.y.is_finite()&&p.x>=0.&&p.y>=0.&&p.x<=f64::from(self.width)&&p.y<=f64::from(self.height)}
}
enum Message{ Open(String,Vec<u8>,bool), Notice(String), Plan(u64,Result<Vec<Mark>,String>),
    #[cfg(not(target_arch="wasm32"))] Bmp(String,String,graintracer_rust::native_image::BmpSource,DynamicImage),
    #[cfg(not(target_arch="wasm32"))] VsiChoices(Vec<graintracer_rust::native_vsi::Choice>),
    #[cfg(not(target_arch="wasm32"))] Vsi(String,String,graintracer_rust::native_vsi::EtsSource,DynamicImage),
    #[cfg(not(target_arch="wasm32"))] Tiff(String,String,graintracer_rust::native_tiff::TiffSource,DynamicImage),
    Detail(DetailKey,Result<RgbaImage,String>),
    Loaded(u64,Box<Message>), PlanProgress(u64,u32), Decoded(Project,DynamicImage)
}
#[derive(Clone,Copy,PartialEq)]enum Tool{Free,Polyline,Line,Erase,Pan,Select,Inside,Edge,RemoveMark,Scale}
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]enum Tab{File,Draw,Edit,Display,Quality,Scale,Intercept,Plan,Settings}
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]
enum UiTheme{Dark,Light}
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]
#[serde(default)]
struct UiPreferences{font_size:f32,theme:UiTheme,tab:Tab,collapsed:bool}
impl Default for UiPreferences{
    fn default()->Self{Self{font_size:14.0,theme:UiTheme::Dark,tab:Tab::File,collapsed:false}}
}
impl UiPreferences{
    fn normalized(mut self)->Self{
        self.font_size=if self.font_size.is_finite(){self.font_size.clamp(10.,24.)}else{14.};self
    }
    #[cfg(not(target_arch="wasm32"))]
    fn path()->Result<std::path::PathBuf,String>{
        let base=std::env::var_os("LOCALAPPDATA").or_else(||std::env::var_os("XDG_CONFIG_HOME")).or_else(||std::env::var_os("HOME").map(|p|std::path::PathBuf::from(p).join(".config").into_os_string())).ok_or("設定保存先が見つかりません")?;
        Ok(std::path::PathBuf::from(base).join("GrainTracerManual").join("ui-settings.json"))
    }
    fn load()->Self{
        #[cfg(not(target_arch="wasm32"))]
        {Self::path().ok().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Self>(&b).ok()).unwrap_or_default().normalized()}
        #[cfg(target_arch="wasm32")]
        {Self::default()}
    }
    fn save(self)->Result<(),String>{
        #[cfg(not(target_arch="wasm32"))]
        {
            let p=Self::path()?;if let Some(parent)=p.parent(){std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;}
            std::fs::write(p,serde_json::to_vec_pretty(&self).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
        }
        #[cfg(target_arch="wasm32")]
        {Ok(())}
    }
    fn apply(self,ctx:&egui::Context){
        let dark=self.theme==UiTheme::Dark;
        ctx.set_theme(if dark{egui::Theme::Dark}else{egui::Theme::Light});
        let mut style=(*ctx.style()).clone();
        let mut v=if dark{egui::Visuals::dark()}else{egui::Visuals::light()};
        if dark{
            v.panel_fill=Color32::from_rgb(32,40,51);v.window_fill=Color32::from_rgb(21,26,33);
            v.extreme_bg_color=Color32::from_rgb(16,20,26);
            v.widgets.inactive.bg_fill=Color32::from_rgb(48,59,73);v.widgets.hovered.bg_fill=Color32::from_rgb(64,81,104);
            v.selection.bg_fill=Color32::from_rgb(21,94,171);
            v.override_text_color=Some(Color32::from_rgb(230,237,243));
        }else{
            v.panel_fill=Color32::from_rgb(242,245,249);v.window_fill=Color32::from_rgb(255,255,255);
            v.extreme_bg_color=Color32::from_rgb(225,231,238);
            v.widgets.inactive.bg_fill=Color32::from_rgb(222,230,240);v.widgets.hovered.bg_fill=Color32::from_rgb(201,218,237);
            v.selection.bg_fill=Color32::from_rgb(170,205,248);
        }
        style.visuals=v;style.spacing.item_spacing=Vec2::new(5.,4.);
        style.spacing.button_padding=Vec2::new(8.,5.);style.spacing.interact_size.y=28.;
        style.spacing.slider_width=74.;style.spacing.combo_width=260.;
        for widget in [&mut style.visuals.widgets.inactive,&mut style.visuals.widgets.hovered,&mut style.visuals.widgets.active]{
            widget.corner_radius=egui::CornerRadius::same(5);
            widget.bg_stroke=egui::Stroke::new(1.,if dark{Color32::from_rgb(82,97,113)}else{Color32::from_rgb(160,177,195)});
        }
        let size=self.font_size;
        for (kind,n) in [(egui::TextStyle::Body,size),(egui::TextStyle::Button,(size-2.).max(8.)),(egui::TextStyle::Small,(size-2.).max(8.)),(egui::TextStyle::Heading,size+4.),(egui::TextStyle::Monospace,size)]{
            let family=if kind==egui::TextStyle::Monospace{egui::FontFamily::Monospace}else{egui::FontFamily::Proportional};
            style.text_styles.insert(kind,egui::FontId::new(n,family));
        }
        ctx.set_style(style);ctx.request_repaint();
    }
    fn panel(self)->Color32{if self.theme==UiTheme::Dark{Color32::from_rgb(32,40,51)}else{Color32::from_rgb(242,245,249)}}
    fn canvas(self)->Color32{if self.theme==UiTheme::Dark{Color32::from_rgb(16,20,26)}else{Color32::from_rgb(225,231,238)}}
    fn hint(self)->Color32{if self.theme==UiTheme::Dark{Color32::from_rgb(170,185,201)}else{Color32::from_rgb(65,78,93)}}
}
#[cfg(not(target_arch="wasm32"))]
fn vsi_choice_label(c:&graintracer_rust::native_vsi::Choice)->String{
    let ets=c.ets.file_name().unwrap_or_default().to_string_lossy();
    if let Some(vsi)=&c.vsi{
        format!("{} / stack{} / {}",vsi.file_name().unwrap_or_default().to_string_lossy(),c.stack.unwrap_or(0),ets)
    }else{
        let parent=c.ets.parent().and_then(|p|p.file_name()).unwrap_or_default().to_string_lossy();
        format!("[ETS単体] {} / {}",parent,ets)
    }
}
#[derive(Clone,PartialEq,Eq,Debug)]
struct DetailKey{hash:String,rect:[u32;4],quality:[i32;4]}
struct DetailView{key:DetailKey,texture:TextureHandle}
fn stroke_path(painter:&egui::Painter,points:&[Pos2],pen:egui::Stroke){
    if points.is_empty()||pen.width<=0.0||pen.color==Color32::TRANSPARENT{return;}
    if points.len()==1{painter.circle_filled(points[0],pen.width/2.,pen.color);return;}
    use lyon_path::{Path,math::point};
    use lyon_tessellation::{StrokeTessellator,StrokeOptions,StrokeVertex,VertexBuffers,BuffersBuilder,LineCap,LineJoin};
    let mut path=Path::builder();path.begin(point(points[0].x,points[0].y));
    for p in &points[1..]{path.line_to(point(p.x,p.y));}path.end(false);
    let path=path.build();let mut mesh=VertexBuffers::<Pos2,u32>::new();
    let opts=StrokeOptions::default().with_line_width(pen.width).with_line_cap(LineCap::Round).with_line_join(LineJoin::Round).with_tolerance(0.15);
    if StrokeTessellator::new().tessellate_path(&path,&opts,&mut BuffersBuilder::new(&mut mesh,|v:StrokeVertex|{let p=v.position();Pos2::new(p.x,p.y)})).is_ok(){
        let mut out=egui::Mesh::default();
        for p in mesh.vertices{out.colored_vertex(p,pen.color);}
        out.indices=mesh.indices;painter.add(egui::Shape::mesh(out));
    }
}
fn ribbon_group(ui:&mut egui::Ui,label:&str,body:impl FnOnce(&mut egui::Ui)){
    ui.vertical(|ui|{
        let response=ui.horizontal(|ui|{ui.set_min_height(32.);body(ui);}).response;
        let w=response.rect.width();ui.allocate_ui_with_layout(Vec2::new(w,15.),egui::Layout::top_down(egui::Align::Center),|ui|{ui.label(egui::RichText::new(label).size((ui.style().text_styles[&egui::TextStyle::Small].size-2.).max(8.)).weak());});
    });
}
fn ribbon_tab(ui:&mut egui::Ui,title:&str,active:bool)->egui::Response{
    let dark=ui.visuals().dark_mode;
    let size=ui.style().text_styles[&egui::TextStyle::Body].size;
    let bg=if active{if dark{Color32::from_rgb(48,60,75)}else{Color32::from_rgb(219,231,245)}}else{Color32::TRANSPARENT};
    let r=ui.add(egui::Button::new(egui::RichText::new(title).size(size)).fill(bg).stroke(egui::Stroke::NONE).min_size(Vec2::new(50.,32.)));
    if active{ui.painter().line_segment([r.rect.left_bottom(),r.rect.right_bottom()],egui::Stroke::new(2.,Color32::from_rgb(114,183,255)));}
    r
}
fn step_f64(ui:&mut egui::Ui,v:&mut f64,min:f64,max:f64,step:f64)->bool{
    let before=*v;ui.horizontal(|ui|{
        if ui.small_button("−").clicked(){*v=(*v-step).clamp(min,max);}
        ui.add(egui::DragValue::new(v).range(min..=max).speed(step));
        if ui.small_button("+").clicked(){*v=(*v+step).clamp(min,max);}
    });before!=*v
}
fn slider_i32(ui:&mut egui::Ui,v:&mut i32,min:i32,max:i32)->bool{
    let before=*v;ui.horizontal(|ui|{
        if ui.small_button("−").clicked(){*v=(*v-1).max(min);}
        ui.add(egui::Slider::new(v,min..=max));
        if ui.small_button("+").clicked(){*v=(*v+1).min(max);}
    });before!=*v
}
fn percent_value(alpha:f64)->i32{if alpha.is_finite(){(alpha.clamp(0.,1.)*100.).round() as i32}else{100}}
fn percent_slider(ui:&mut egui::Ui,alpha:&mut f64){
    let mut n=percent_value(*alpha);
    slider_i32(ui,&mut n,0,100);
    *alpha=f64::from(n)/100.;
    ui.label("%");
}
fn result_jpg_path(kind:&str,path:&std::path::Path,stem:&str)->Option<std::path::PathBuf>{
    (kind=="csv").then(||path.with_file_name(format!("{stem}_測定結果.jpg")))
}
fn measurement_visibility_control(ui:&mut egui::Ui,visible:&mut bool){
    let dark=ui.visuals().dark_mode;
    let (fill,border,ink)=match (dark,*visible){
        (true,true)=>(Color32::from_rgb(25,69,109),Color32::from_rgb(114,183,255),Color32::from_rgb(235,246,255)),
        (true,false)=>(Color32::from_rgb(38,49,63),Color32::from_rgb(114,183,255),Color32::from_rgb(217,232,249)),
        (false,true)=>(Color32::from_rgb(216,235,255),Color32::from_rgb(35,105,178),Color32::from_rgb(18,56,96)),
        (false,false)=>(Color32::from_rgb(239,245,252),Color32::from_rgb(81,127,176),Color32::from_rgb(28,56,88)),
    };
    egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.5_f32,border))
        .corner_radius(egui::CornerRadius::same(5)).inner_margin(egui::Margin::symmetric(10,5))
        .show(ui,|ui|{
            ui.checkbox(visible,egui::RichText::new("測定線・交点表示").strong().color(ink))
                .on_hover_text("切片法の測定線と交点の表示・非表示を切り替えます");
        });
}
fn slider_f64(ui:&mut egui::Ui,v:&mut f64,min:f64,max:f64,step:f64)->bool{
    let before=*v;ui.horizontal(|ui|{
        if ui.small_button("−").clicked(){*v=(*v-step).clamp(min,max);}
        ui.add(egui::Slider::new(v,min..=max).step_by(step));
        if ui.small_button("+").clicked(){*v=(*v+step).clamp(min,max);}
    });before!=*v
}
struct App{
    p:Option<Project>, image:Option<DynamicImage>, texture:Option<TextureHandle>,
    #[cfg(not(target_arch="wasm32"))] bmp:Option<graintracer_rust::native_image::BmpSource>,
    #[cfg(not(target_arch="wasm32"))] ets:Option<graintracer_rust::native_vsi::EtsSource>,
    #[cfg(not(target_arch="wasm32"))] tiff:Option<graintracer_rust::native_tiff::TiffSource>,
    #[cfg(not(target_arch="wasm32"))] vsi_choices:Vec<graintracer_rust::native_vsi::Choice>,
    #[cfg(not(target_arch="wasm32"))] vsi_choice:usize,
    tx:Sender<Message>,rx:Receiver<Message>, tab:Tab,tool:Tool,
    zoom:f32, offset:Vec2, fit:bool, draft:Vec<Point>, undo:Vec<(Arc<Vec<Stroke>>,Vec<Point>)>,redo:Vec<(Arc<Vec<Stroke>>,Vec<Point>)>,
    width:f64,color:Color32,opacity:f64,show_strokes:bool,show_intercepts:bool,show_marks:bool,
    cal:[f64;2],scale_length:f64,brightness:i32,contrast:i32,saturation:i32,sharpness:i32,rows:Vec<Intercept>,status:String,
    selected:Option<usize>,edit_width:f64,snap:bool,image_alpha:f64,overlay_alpha:f64,collapsed:bool,
    revision:u64,plan_busy:bool,plan_verified:bool,scale_mm:bool,
    ui_prefs:UiPreferences, suggestions:Vec<pixels::Suggestion>,
    detail:Option<DetailView>,detail_target:Option<DetailKey>,detail_inflight:bool,detail_failed:Option<DetailKey>,detail_changed:std::time::Instant,
    dirty:bool,changed_at:std::time::Instant,last_prefs:Value,view_size:Vec2,save_state:String,
    load_epoch:Arc<AtomicU64>,loading:bool,detail_cancel:Arc<AtomicBool>,plan_progress:u32,plan_cancel:Arc<AtomicBool>,
    detail_level:Option<u32>,ribbon_focus:bool,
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
        Self{p:None,image:None,texture:None,#[cfg(not(target_arch="wasm32"))]bmp:None,#[cfg(not(target_arch="wasm32"))]ets:None,#[cfg(not(target_arch="wasm32"))]tiff:None,#[cfg(not(target_arch="wasm32"))]vsi_choices:vec![],#[cfg(not(target_arch="wasm32"))]vsi_choice:0,tx,rx,tab:Tab::File,tool:Tool::Free,zoom:1.,offset:Vec2::ZERO,fit:true,draft:vec![],undo:vec![],redo:vec![],width:3.,color:Color32::from_rgb(255,48,48),opacity:1.,show_strokes:true,show_intercepts:false,show_marks:false,cal:[1.,1.],scale_length:100.,brightness:0,contrast:0,saturation:0,sharpness:0,rows:vec![],status:"準備完了：画像ファイルを選択してください".into(),selected:None,edit_width:3.,snap:true,image_alpha:1.,overlay_alpha:1.,collapsed:false,revision:0,plan_busy:false,plan_verified:false,scale_mm:false,ui_prefs:UiPreferences::load(),suggestions:vec![],detail:None,detail_target:None,detail_inflight:false,detail_failed:None,detail_changed:std::time::Instant::now(),dirty:false,changed_at:std::time::Instant::now(),last_prefs:Value::Null,view_size:Vec2::ZERO,save_state:String::new(),load_epoch:Arc::new(AtomicU64::new(0)),loading:false,detail_cancel:Arc::new(AtomicBool::new(false)),plan_progress:0,plan_cancel:Arc::new(AtomicBool::new(false)),detail_level:None,ribbon_focus:false}
    }
    fn brush_preferences(&self)->Value{
        json!({"color":hex(self.color),"width":self.width,"opacity":self.opacity,"tool":match self.tool{Tool::Free=>"free",Tool::Polyline=>"poly",Tool::Line=>"line",Tool::Erase=>"erase",Tool::Pan=>"pan",Tool::Select=>"select",_=>"free"},
            "snap":self.snap,"show":self.show_strokes,"imageOpacity":self.image_alpha*100.,"layerOpacity":self.overlay_alpha*100.,
            "quality":{"brightness":self.brightness,"contrast":self.contrast,"saturation":self.saturation,"sharpness":self.sharpness}})
    }
    fn restore_brush(&mut self,v:&Value){
        if let Some(c)=v["color"].as_str().filter(|c|c.len()==7&&c.starts_with('#')&&c[1..].bytes().all(|b|b.is_ascii_hexdigit())){self.color=color(c);}
        if let Some(x)=v["width"].as_f64().filter(|x|x.is_finite()){self.width=x.clamp(1.,100.);}
        if let Some(x)=v["opacity"].as_f64(){self.opacity=x.clamp(0.,1.);}
        if let Some(x)=v["imageOpacity"].as_f64(){self.image_alpha=(x/100.).clamp(0.,1.);}
        if let Some(x)=v["layerOpacity"].as_f64(){self.overlay_alpha=(x/100.).clamp(0.,1.);}
        if let Some(x)=v["snap"].as_bool(){self.snap=x;}
        if let Some(x)=v["show"].as_bool(){self.show_strokes=x;}
        if let Some(t)=v["tool"].as_str(){self.tool=match t{"poly"=>Tool::Polyline,"line"=>Tool::Line,"erase"=>Tool::Erase,"pan"=>Tool::Pan,"select"=>Tool::Select,_=>Tool::Free};}
        for (k,dst,min,max) in [("brightness",&mut self.brightness,-50,50),("contrast",&mut self.contrast,-50,50),("saturation",&mut self.saturation,-100,100),("sharpness",&mut self.sharpness,0,100)]{if let Some(x)=v["quality"][k].as_f64(){*dst=x.round().clamp(min as f64,max as f64) as i32;}}
    }
    fn mark_dirty(&mut self){self.dirty=true;self.changed_at=std::time::Instant::now();self.save_state="自動保存待ち…".into();}
    fn snapshot(&self)->Option<Value>{
        let p=self.p.as_ref()?;if p.source.is_null(){return None;}
        let marks=p.marks.iter().map(|m|json!({"x":m.x,"y":m.y,"kind":if m.edge{"edge"}else{"inside"}})).collect::<Vec<_>>();
        let cal=p.calibration.map(|a|json!({"x":a[0],"y":a[1],"label":if p.cal_label.is_empty(){"手動入力"}else{p.cal_label.as_str()}}));
        Some(json!({"format":"graintracer-manual","formatVersion":1,"source":p.source,"strokes":p.strokes,
         "planimetric":{"scope":"full-image-v1","visible":self.show_marks,"marks":marks,"origin":p.plan_origin,"verified":self.plan_verified&&!p.plan_stale,"stale":p.plan_stale,"raster":if p.plan_origin=="manual"{None}else{Some(format!("{}×{}",p.width,p.height))}},
         "measurement":{"calibration":cal,"visible":self.show_intercepts,"mergeTolerance":p.tolerance,"overrides":p.overrides},
         "settings":self.brush_preferences(),"view":{"zoom":self.zoom,"centerX":(self.view_size.x/2.-self.offset.x)/self.zoom,"centerY":(self.view_size.y/2.-self.offset.y)/self.zoom}}))
    }
    #[cfg(not(target_arch="wasm32"))]
    fn autosave_path(&self)->Option<std::path::PathBuf>{
        let key=self.p.as_ref()?.source["fingerprint"].as_str()?.replace(':',"_");
        if key.is_empty()||!key.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return None;}
        Some(UiPreferences::path().ok()?.parent()?.join("autosave").join(format!("{key}.json")))
    }
    fn flush_autosave(&mut self){
        if !self.dirty{return;}
        #[cfg(not(target_arch="wasm32"))]
        if let (Some(p),Some(v))=(self.autosave_path(),self.snapshot()){
            match serde_json::to_vec(&v).map_err(|e|e.to_string()).and_then(|b|workspace::write_json(&p,&b)){
                Ok(())=>{self.dirty=false;self.save_state="自動保存済み".into();},
                Err(e)=>{self.dirty=false;self.save_state=format!("自動保存失敗：{e}");}
            }
        }
    }
    fn restore_workspace(&mut self,b:&[u8])->Result<(),String>{
        let v:Value=serde_json::from_slice(b).map_err(|e|e.to_string())?;
        let current=self.p.as_ref().ok_or("先に同じ元画像を開いてください")?;
        if v["format"]=="graintracer-rust"{
            let mut p:Project=serde_json::from_value(v).map_err(|e|e.to_string())?;
            if !p.valid()||p.hash!=current.hash||p.width!=current.width||p.height!=current.height{return Err("元画像不一致または作業JSON不正".into());}
            p.source=current.source.clone();self.cal=p.calibration.unwrap_or([1.,1.]);self.plan_verified=p.plan_verified_saved;self.p=Some(p);return Ok(());
        }
        if v["format"]!="graintracer-manual"||v["formatVersion"]!=1||current.source.is_null()||v["source"]["fingerprint"]!=current.source["fingerprint"]||v["source"]["width"].as_u64()!=Some(current.width as u64)||v["source"]["height"].as_u64()!=Some(current.height as u64){return Err("元画像不一致または作業JSON形式不正".into());}
        let mut p=current.clone();
        p.strokes=serde_json::from_value(v["strokes"].clone()).map_err(|e|e.to_string())?;
        let m=&v["measurement"];let c=&m["calibration"];
        p.calibration=if c.is_null(){None}else{Some([c["x"].as_f64().ok_or("X校正値不正")?,c["y"].as_f64().ok_or("Y校正値不正")?])};
        p.cal_label=c["label"].as_str().unwrap_or("手動入力").into();
        p.tolerance=m["mergeTolerance"].as_f64().unwrap_or(0.);p.overrides=std::array::from_fn(|i|m["overrides"].get(i).and_then(Value::as_f64));
        let q=&v["planimetric"];p.marks=Arc::new(vec![]);p.plan_stale=false;p.plan_origin="manual".into();p.plan_verified_saved=false;
        if q["scope"]=="full-image-v1"{
            if let Some(a)=q["marks"].as_array(){for n in a{let Some(x)=n["x"].as_f64()else{continue};let Some(y)=n["y"].as_f64()else{continue};let kind=n["kind"].as_str().unwrap_or("");if matches!(kind,"inside"|"edge")&&p.in_bounds(Point{x,y}){Arc::make_mut(&mut p.marks).push(Mark{x,y,edge:kind=="edge"});}}}
            p.plan_stale=q["stale"].as_bool().unwrap_or(false);p.plan_origin=match q["origin"].as_str(){Some("auto")=>"auto",Some("edited")=>"edited",_=>"manual"}.into();
            p.plan_verified_saved=q["verified"].as_bool().unwrap_or(false)&&!p.plan_stale;
        }
        if !p.valid(){return Err("不正な描画・校正データ".into());}
        self.cal=p.calibration.unwrap_or([1.,1.]);self.plan_verified=p.plan_verified_saved;self.p=Some(p);
        self.show_intercepts=m["visible"].as_bool().unwrap_or(false);self.show_marks=q["visible"].as_bool().unwrap_or(false);
        self.restore_brush(&v["settings"]);
        let view=&v["view"];
        if let (Some(z),Some(x),Some(y))=(view["zoom"].as_f64(),view["centerX"].as_f64(),view["centerY"].as_f64()){
            if z.is_finite()&&z>0.&&z<=32.&&x.is_finite()&&y.is_finite()&&self.view_size.x>0.&&self.view_size.y>0.{self.zoom=z as f32;self.offset=self.view_size/2.-Vec2::new(x as f32,y as f32)*self.zoom;self.fit=false;}
        }Ok(())
    }
    fn restore_autosave(&mut self,ctx:&egui::Context){
        self.dirty=false;self.save_state="新規作業：未保存".into();
        #[cfg(not(target_arch="wasm32"))]
        if let Some(path)=self.autosave_path(){if path.exists(){
            match std::fs::read(&path).map_err(|e|e.to_string()).and_then(|b|self.restore_workspace(&b)){
                Ok(())=>{self.save_state="自動保存から復元".into();self.update_texture(ctx);self.recalc();},
                Err(e)=>{self.save_state=format!("自動保存復元失敗：{e}");}
            }
        }}
    }
    fn begin_load(&mut self)->u64{
        self.detail_cancel.store(true,Ordering::Relaxed);
        self.loading=true;self.detail_target=None;self.detail_failed=None;self.status="読み込み中…".into();
        self.load_epoch.fetch_add(1,Ordering::Relaxed).wrapping_add(1)
    }
    fn cancel_load(&mut self){
        self.load_epoch.fetch_add(1,Ordering::Relaxed);self.loading=false;
        self.detail_cancel.store(true,Ordering::Relaxed);self.detail_target=None;self.detail_failed=None;self.status="読み込みをキャンセルしました".into();
    }
    #[cfg(not(target_arch="wasm32"))]
    fn start_paths(&mut self,ctx:&egui::Context,paths:Vec<std::path::PathBuf>){
        if paths.is_empty(){return;}
        let id=self.begin_load();let epoch=self.load_epoch.clone();let tx=self.tx.clone();let ctx=ctx.clone();
        std::thread::spawn(move||{
            let cancel=||epoch.load(Ordering::Relaxed)!=id;
            let result=read_paths(paths,&cancel).unwrap_or_else(Message::Notice);
            let _=tx.send(Message::Loaded(id,Box::new(result)));ctx.request_repaint();
        });
    }
    fn open(&mut self,ctx:&egui::Context,json:bool){
        let id=self.begin_load();let epoch=self.load_epoch.clone();let tx=self.tx.clone();let ctx=ctx.clone();
        #[cfg(not(target_arch="wasm32"))]
        std::thread::spawn(move||{
            let d=if json{rfd::FileDialog::new().add_filter("JSON",&["json"])}else{rfd::FileDialog::new().add_filter("Image",&["bmp","png","jpg","jpeg","tif","tiff","webp","vsi","ets"])};
            let cancel=||epoch.load(Ordering::Relaxed)!=id;
            let result=if let Some(path)=d.pick_file(){read_paths(vec![path],&cancel).unwrap_or_else(Message::Notice)}else{Message::Notice("ファイル選択をキャンセルしました".into())};
            let _=tx.send(Message::Loaded(id,Box::new(result)));ctx.request_repaint();
        });
        #[cfg(target_arch="wasm32")]
        wasm_bindgen_futures::spawn_local(async move{
            let d=if json{rfd::AsyncFileDialog::new().add_filter("JSON",&["json"])}else{rfd::AsyncFileDialog::new().add_filter("Image",&["bmp","png","jpg","jpeg","tif","tiff","webp"])};
            let result=if let Some(file)=d.pick_file().await{Message::Open(file.file_name(),file.read().await,json)}else{Message::Notice("ファイル選択をキャンセルしました".into())};
            let _=tx.send(Message::Loaded(id,Box::new(result)));ctx.request_repaint();
        });
    }
    #[cfg(not(target_arch="wasm32"))]
    fn open_vsi_folder(&mut self,ctx:&egui::Context){
        let id=self.begin_load();let epoch=self.load_epoch.clone();let tx=self.tx.clone();let ctx=ctx.clone();
        std::thread::spawn(move||{
            let cancel=||epoch.load(Ordering::Relaxed)!=id;
            let result=if let Some(path)=rfd::FileDialog::new().pick_folder(){read_paths(vec![path],&cancel).unwrap_or_else(Message::Notice)}else{Message::Notice("フォルダ選択をキャンセルしました".into())};
            let _=tx.send(Message::Loaded(id,Box::new(result)));ctx.request_repaint();
        });
    }
    #[cfg(not(target_arch="wasm32"))]
    fn open_vsi_choice(&mut self,ctx:&egui::Context){
        let Some(choice)=self.vsi_choices.get(self.vsi_choice).cloned()else{return;};
        let id=self.begin_load();let epoch=self.load_epoch.clone();let tx=self.tx.clone();let ctx=ctx.clone();
        self.status="VSI / ETS 読み込み中…".into();
        std::thread::spawn(move||{
            let cancel=||epoch.load(Ordering::Relaxed)!=id;
            let result=(||->Result<Message,String>{
                let source=graintracer_rust::native_vsi::EtsSource::open(&choice)?;
                let preview=source.region_cancel(0,0,source.width,source.height,2400,&cancel)?;
                let hash=full_hash(std::iter::once(&choice.ets).chain(choice.vsi.iter()),&cancel)?;
                let name=if let Some(vsi)=&choice.vsi{format!("{}_stack{}_{}",vsi.file_stem().unwrap_or_default().to_string_lossy(),choice.stack.unwrap_or(0),choice.ets.file_name().unwrap_or_default().to_string_lossy())}else{choice.ets.file_name().unwrap_or_default().to_string_lossy().into_owned()};
                Ok(Message::Vsi(name,hash,source,DynamicImage::ImageRgba8(preview)))
            })();let _=tx.send(Message::Loaded(id,Box::new(result.unwrap_or_else(Message::Notice))));ctx.request_repaint();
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
        self.flush_autosave();
        if json{
            self.restore_workspace(&b)?;
            self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);
            self.update_texture(ctx);self.recalc();self.mark_dirty();return Ok(());
        }
        let (p,im)=decode_regular(name,b,&||false)?;self.apply_decoded(ctx,p,im);Ok(())
    }
    fn apply_decoded(&mut self,ctx:&egui::Context,p:Project,im:DynamicImage){
        self.flush_autosave();self.p=Some(p);
        self.image=Some(im);
        #[cfg(not(target_arch="wasm32"))]
        {self.bmp=None;self.ets=None;self.tiff=None;}
        self.cal=[1.,1.];self.undo.clear();self.redo.clear();self.draft.clear();self.rows.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();self.restore_autosave(ctx);self.status="画像読み込み完了".into();
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_bmp(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_image::BmpSource,preview:DynamicImage){
        self.flush_autosave();
        let (w,h,depth)=(source.header.width,source.header.height,u32::from(source.header.bit_depth));
        let fp=workspace::fingerprint_file(&source.path,w,h,depth);let mut p=Project::new(name.clone(),hash,w,h);
        if let Ok(fp)=fp{p.source=json!({"name":name,"size":source.header.actual_file_size,"width":w,"height":h,"bitDepth":depth,"fingerprint":fp});}
        self.p=Some(p);
        self.bmp=Some(source);self.ets=None;self.tiff=None;self.image=Some(preview);self.cal=[1.,1.];self.undo.clear();self.redo.clear();self.draft.clear();
        self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();
        self.status="BMP読み込み完了（部分読み込み）".into();self.restore_autosave(ctx);
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_vsi(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_vsi::EtsSource,preview:DynamicImage){
        self.flush_autosave();let mut p=Project::new(name.clone(),hash,source.width,source.height);
        // Do not apply metadata calibration if source geometry is uncertain.
        p.calibration=if source.origin_known&&!source.estimated_size{source.calibration}else{None};p.cal_label=format!("VSIメタデータ (stack{})",source.stack.unwrap_or(0));
        if let Ok(ef)=workspace::fingerprint_file(&source.path,source.width,source.height,source.bit_depth){
            let vf=if let Some(vsi)=&source.vsi_path{workspace::fingerprint_file(vsi,source.width,source.height,source.bit_depth)}else{Ok("standalone".into())};
            if let Ok(vf)=vf{p.source=json!({"name":name,"vsiName":source.vsi_path.as_ref().and_then(|p|p.file_name()).map(|n|n.to_string_lossy().into_owned()),"size":std::fs::metadata(&source.path).map(|m|m.len()).unwrap_or(0),"width":source.width,"height":source.height,"bitDepth":source.bit_depth,"fingerprint":format!("ets:{ef}:{vf}"),"format":"vsi-ets","sizeSource":if source.estimated_size{"tile-grid"}else{"ets-header"},"originKnown":source.origin_known,"stack":source.stack});}
        }
        self.cal=p.calibration.unwrap_or([1.,1.]);
        self.status=format!("VSI / ETS 読み込み完了 ｜ {} ｜ {}",if source.estimated_size{"寸法推定・要確認"}else{"寸法取得済み"},if source.origin_known{"原点取得済み"}else{"原点未検証"});
        self.p=Some(p);self.bmp=None;self.tiff=None;self.ets=Some(source);self.image=Some(preview);
        self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();self.restore_autosave(ctx);
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_tiff(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_tiff::TiffSource,preview:DynamicImage){
        self.flush_autosave();let mut p=Project::new(name.clone(),hash,source.width,source.height);p.calibration=source.calibration;p.cal_label="OME-TIFFメタデータ".into();
        if let Ok(fp)=workspace::fingerprint_file(&source.path,source.width,source.height,source.bit_depth){p.source=json!({"name":name,"size":std::fs::metadata(&source.path).map(|m|m.len()).unwrap_or(0),"width":source.width,"height":source.height,"bitDepth":source.bit_depth,"fingerprint":fp});}
        self.cal=p.calibration.unwrap_or([1.,1.]);self.p=Some(p);self.bmp=None;self.ets=None;self.tiff=Some(source);self.image=Some(preview);
        self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;
        self.update_texture(ctx);self.recalc();self.status="TIFF読み込み完了（部分読み込み）".into();self.restore_autosave(ctx);
    }
    #[cfg(not(target_arch="wasm32"))]
    fn request_detail(&mut self,ctx:&egui::Context,rect:Rect){
        if self.loading{return;}
        let Some(p)=&self.p else{return;};let Some(im)=&self.image else{return;};
        let needed=(self.bmp.is_some()||self.ets.is_some()||self.tiff.is_some())&&self.zoom>1.15*(im.width() as f32/p.width as f32).min(im.height() as f32/p.height as f32);
        if !needed{self.detail_cancel.store(true,Ordering::Relaxed);self.detail=None;self.detail_target=None;self.detail_level=None;return;}
        let x=(-self.offset.x/self.zoom).floor().clamp(0.,p.width as f32) as u32;
        let y=(-self.offset.y/self.zoom).floor().clamp(0.,p.height as f32) as u32;
        let right=((rect.width()-self.offset.x)/self.zoom).ceil().clamp(0.,p.width as f32) as u32;
        let bottom=((rect.height()-self.offset.y)/self.zoom).ceil().clamp(0.,p.height as f32) as u32;
        if right<=x||bottom<=y{return;}
        let key=DetailKey{hash:p.hash.clone(),rect:[x,y,right-x,bottom-y],quality:[self.brightness,self.contrast,self.saturation,self.sharpness]};
        if self.detail_target.as_ref()!=Some(&key){self.detail_failed=None;self.detail_cancel.store(true,Ordering::Relaxed);self.detail_target=Some(key.clone());self.detail_changed=std::time::Instant::now();}
        if self.detail_inflight||self.detail.as_ref().is_some_and(|d|d.key==key)||self.detail_failed.as_ref()==Some(&key){return;}
        let delay=std::time::Duration::from_millis(120);let elapsed=self.detail_changed.elapsed();
        if elapsed<delay{ctx.request_repaint_after(delay-elapsed);return;}
        let (bmp,ets,tiff)=(self.bmp.clone(),self.ets.clone(),self.tiff.clone());let tx=self.tx.clone();let ctx=ctx.clone();
        self.detail_inflight=true;self.detail_cancel=Arc::new(AtomicBool::new(false));let token=self.detail_cancel.clone();
        std::thread::spawn(move||{
            let cancel=||token.load(Ordering::Relaxed);
            let [x,y,w,h]=key.rect;
            let result=(||->Result<RgbaImage,String>{
                let mut im=if let Some(s)=ets{s.region_cancel(x,y,w,h,2048,&cancel)?}else if let Some(s)=bmp{s.region_cancel(x,y,w,h,2048,&cancel)?}else if let Some(s)=tiff{s.region_cancel(x,y,w,h,2048,&cancel)?}else{return Err("詳細画像なし".into());};
                let(w,h)=im.dimensions();let [b,c,s,k]=key.quality;pixels::adjust(im.as_mut(),w,h,b as f64,c as f64,s as f64,k as f64).map_err(str::to_owned)?;Ok(im)
            })();let _=tx.send(Message::Detail(key,result));ctx.request_repaint();
        });
    }
    fn update_texture(&mut self,ctx:&egui::Context){
        self.suggestions.clear();self.detail_cancel.store(true,Ordering::Relaxed);self.detail=None;self.detail_level=None;self.detail_target=None;self.detail_failed=None;
        if let Some(im)=&self.image{
            let mut preview=im.thumbnail(2400,2400).to_rgba8();
            let (w,h)=preview.dimensions();let _=pixels::adjust(preview.as_mut(),w,h,self.brightness as f64,self.contrast as f64,self.saturation as f64,self.sharpness as f64);
            self.suggestions=pixels::recommend(preview.as_raw());
            let c=egui::ColorImage::from_rgba_unmultiplied([preview.width() as usize,preview.height() as usize],preview.as_raw());
            self.texture=Some(ctx.load_texture("preview",c,egui::TextureOptions::LINEAR));
        }
    }
    fn checkpoint(&mut self){self.mark_dirty();if let Some(p)=&self.p{self.undo.push((p.strokes.clone(),if self.tool==Tool::Polyline{self.draft.clone()}else{vec![]}));if self.undo.len()>500{self.undo.remove(0);}self.redo.clear();}}
    fn history(&mut self,redo:bool){
        if self.plan_busy{return;}
        let (from,to)=if redo{(&mut self.redo,&mut self.undo)}else{(&mut self.undo,&mut self.redo)};
        if let (Some((strokes,draft)),Some(p))=(from.pop(),self.p.as_mut()){
            let changed=!Arc::ptr_eq(&strokes,&p.strokes);
            to.push((std::mem::replace(&mut p.strokes,strokes),std::mem::replace(&mut self.draft,draft)));
            self.selected=None;if !self.draft.is_empty(){self.tool=Tool::Polyline;}
            if changed{self.invalidate();}else{self.mark_dirty();}
        }
    }
    fn invalidate(&mut self){self.mark_dirty();self.revision=self.revision.wrapping_add(1);self.plan_verified=false;if let Some(p)=&mut self.p{if !p.marks.is_empty(){p.plan_stale=true;}p.plan_verified_saved=false;p.overrides=[None;6];}self.recalc();}
    fn recalc(&mut self){self.rows=self.p.as_ref().map(|p|measure::intercepts(&p.strokes,p.width,p.height,p.tolerance)).unwrap_or_default();}
    fn finish(&mut self){if self.draft.len()<2{self.cancel_draft();return;}if self.tool!=Tool::Polyline{let draft=std::mem::take(&mut self.draft);self.checkpoint();self.draft=draft;}else{self.redo.clear();}if let Some(p)=&mut self.p{Arc::make_mut(&mut p.strokes).push(Stroke{points:std::mem::take(&mut self.draft),width:self.width,color:hex(self.color),opacity:self.opacity});}self.invalidate();}
    fn actual_rows(&self)->Vec<Intercept>{
        let mut rows=self.rows.clone();if let Some(p)=&self.p{for (i,r) in rows.iter_mut().enumerate(){if let Some(n)=p.overrides[i]{r.count=n;r.overlap=false;}}}rows
    }
    fn auto_plan(&mut self,ctx:&egui::Context){
        if self.plan_busy||self.loading{return;}
        if let Some(p)=&self.p{
            if p.strokes.is_empty(){return;}
            let trace=p.strokes.clone();let(w,h)=(p.width,p.height);let rev=self.revision;
            let tx=self.tx.clone();let ctx=ctx.clone();
            self.plan_busy=true;self.plan_progress=0;self.plan_cancel=Arc::new(AtomicBool::new(false));let cancel=self.plan_cancel.clone();self.show_marks=true;self.status="求積法：原画像走査中…".into();
            #[cfg(not(target_arch="wasm32"))]
            std::thread::spawn(move||{let result=measure::plan_components_progress(&trace,w,h,|p|{if cancel.load(Ordering::Relaxed){return false;}let _=tx.send(Message::PlanProgress(rev,p));ctx.request_repaint();true});let _=tx.send(Message::Plan(rev,result));ctx.request_repaint();});
            #[cfg(target_arch="wasm32")]
            {let _=tx.send(Message::Plan(rev,measure::plan_components(&trace,w,h)));ctx.request_repaint();}
        }
    }
    fn snap_point(&self,q:Point)->Point{
        if !self.snap{return q;}
        let mut best=q;let mut d=10.0/f64::from(self.zoom);
        if let Some(p)=&self.p{for s in p.strokes.iter(){for a in [s.points.first(),s.points.last()].into_iter().flatten(){let n=(q.x-a.x).hypot(q.y-a.y);if n<d{d=n;best=*a;}}}}best
    }
    fn choose_tool(&mut self,t:Tool){if self.tool!=t{self.cancel_draft();self.tool=t;}}
    fn cancel_draft(&mut self){
        if self.tool==Tool::Polyline&&!self.draft.is_empty(){if let Some(p)=&self.p{while self.undo.last().is_some_and(|(prev,_)|Arc::ptr_eq(&p.strokes,prev)){self.undo.pop();}}self.redo.clear();}
        self.draft.clear();self.selected=None;
    }
    fn change_width(&mut self,all:bool){
        if self.p.is_none(){return;}
        if !all && self.selected.is_none(){return;}
        self.checkpoint();
        if let Some(p)=&mut self.p{for(i,s)in Arc::make_mut(&mut p.strokes).iter_mut().enumerate(){if all||self.selected==Some(i){s.width=self.edit_width.clamp(1.,100.);}}}
        self.invalidate();
    }
    fn tool_name(&self)->&'static str{match self.tool{Tool::Free=>"ペン",Tool::Polyline=>"折れ線",Tool::Line=>"直線",Tool::Erase=>"線を削除",Tool::Pan=>"移動",Tool::Select=>"線を選択",Tool::Inside=>"内部粒 +1",Tool::Edge=>"境界粒 +0.5",Tool::RemoveMark=>"マーカー削除",Tool::Scale=>"スケールバー2点"}}
    fn click(&mut self,q:Point){
        if !self.p.as_ref().is_some_and(|p|p.in_bounds(q)){return;}
        match self.tool{
            Tool::Polyline|Tool::Line=>{let q=self.snap_point(q);if self.tool==Tool::Polyline{self.checkpoint();}self.draft.push(q);if self.tool==Tool::Line&&self.draft.len()==2{self.finish();}},
            Tool::Erase=>{let p=self.p.as_ref().unwrap();let hit=p.strokes.iter().rposition(|s|s.points.windows(2).any(|v|distance(q,v[0],v[1])<=s.width/2.+8./f64::from(self.zoom)));if let Some(i)=hit{self.checkpoint();Arc::make_mut(&mut self.p.as_mut().unwrap().strokes).remove(i);self.selected=None;self.invalidate();}},
            Tool::Select=>{let p=self.p.as_ref().unwrap();self.selected=p.strokes.iter().rposition(|s|s.points.windows(2).any(|v|distance(q,v[0],v[1])<=s.width/2.+8./f64::from(self.zoom)));if let Some(i)=self.selected{self.edit_width=p.strokes[i].width;}},
            Tool::Inside|Tool::Edge=>{if self.p.as_ref().is_some_and(|p|p.plan_stale){self.status="粒界変更あり：再検出またはリセットしてください".into();return;}self.mark_dirty();self.revision=self.revision.wrapping_add(1);self.plan_verified=false;let edge=self.tool==Tool::Edge;let p=self.p.as_mut().unwrap();if p.plan_stale{self.status="粒界変更あり：再検出またはリセットしてください".into();return;}if p.plan_origin=="auto"{p.plan_origin="edited".into();}p.plan_verified_saved=false;let marks=Arc::make_mut(&mut p.marks);if let Some(m)=marks.iter_mut().find(|m|(m.x-q.x).hypot(m.y-q.y)<6./f64::from(self.zoom)){m.edge=edge;}else{marks.push(Mark{x:q.x,y:q.y,edge});}},
            Tool::RemoveMark=>{if self.p.as_ref().is_some_and(|p|p.plan_stale){return;}let hit=self.p.as_ref().unwrap().marks.iter().position(|m|(m.x-q.x).hypot(m.y-q.y)<10./f64::from(self.zoom));if let Some(i)=hit{self.mark_dirty();{let p=self.p.as_mut().unwrap();Arc::make_mut(&mut p.marks).remove(i);if p.plan_origin=="auto"{p.plan_origin="edited".into();}p.plan_verified_saved=false;}self.revision=self.revision.wrapping_add(1);self.plan_verified=false;}},
            Tool::Scale=>{if self.draft.len()>=2{self.draft.clear();}self.draft.push(q);},
            Tool::Pan|Tool::Free=>{}
        }
    }
    fn results(&self,plan:bool,jpg:[u32;2])->Vec<Vec<String>>{
        let Some(p)=&self.p else{return vec![];};let cal=p.calibration.map(|c|report::Calibration{x:c[0],y:c[1]});
        let label=if p.cal_label.is_empty(){"手動入力"}else{p.cal_label.as_str()};
        if plan{let inside=p.marks.iter().filter(|m|!m.edge).count();report::plan_rows(p.width,p.height,inside,p.marks.len()-inside,cal,label,&p.plan_origin,self.plan_verified&&!p.plan_stale,jpg)}
        else{report::intercept_rows(&self.rows,p.overrides,cal,label,p.tolerance,jpg)}
    }
    fn export_boundaries(&mut self,ctx:&egui::Context,kind:&str){
        let Some(p)=&self.p else{return;};
        let name=p.name.rsplit_once('.').map_or(p.name.as_str(),|v|v.0).to_owned();
        if kind=="svg"{match graintracer_rust::boundary_export::svg(&p.strokes,p.width,p.height){Ok(b)=>self.save(ctx,format!("{name}.boundaries.svg"),b),Err(e)=>self.status=e}return;}
        let Some(raw)=&self.image else{return;};let im=raw.thumbnail(2400,2400).to_rgba8();
        let im=if kind=="mask"{RgbaImage::new(im.width(),im.height())}else{im};
        let strokes=p.strokes.clone();let(w,h)=(p.width,p.height);
        let filename=if kind=="mask"{format!("{name}.boundaries.preview.png")}else{format!("{name}.preview.png")};
        #[cfg(not(target_arch="wasm32"))]
        {let tx=self.tx.clone();let ctx=ctx.clone();self.status="PNG生成中…".into();std::thread::spawn(move||{
            let result=graintracer_rust::boundary_export::png(im,&strokes,w,h).and_then(|b|{let Some(path)=rfd::FileDialog::new().add_filter("PNG",&["png"]).set_file_name(&filename).save_file()else{return Ok("PNG出力をキャンセルしました".into());};std::fs::write(&path,b).map_err(|e|e.to_string())?;Ok(format!("PNGを保存しました：{}",path.display()))});
            let _=tx.send(Message::Notice(result.unwrap_or_else(|e|format!("PNG出力失敗：{e}"))));ctx.request_repaint();
        });}
        #[cfg(target_arch="wasm32")]
        match graintracer_rust::boundary_export::png(im,&strokes,w,h){Ok(b)=>self.save(ctx,filename,b),Err(e)=>self.status=e}
    }
    fn annotated(&self,plan:bool)->Result<(Vec<u8>,[u32;2]),String>{
        let p=self.p.as_ref().ok_or("No image")?;
        #[cfg(not(target_arch="wasm32"))]
        let mut im=if let Some(ets)=&self.ets{ets.preview(4096)?}else if let Some(bmp)=&self.bmp{bmp.preview(4096)?}else if let Some(tiff)=&self.tiff{tiff.preview(4096)?}else{self.image.as_ref().ok_or("No image")?.thumbnail(4096,4096).to_rgba8()};
        #[cfg(target_arch="wasm32")]
        let mut im=self.image.as_ref().ok_or("No image")?.thumbnail(4096,4096).to_rgba8();
        let(w,h)=im.dimensions();pixels::adjust(im.as_mut(),w,h,self.brightness as f64,self.contrast as f64,self.saturation as f64,self.sharpness as f64).map_err(str::to_owned)?;
        let (sx,sy)=(f64::from(im.width())/f64::from(p.width),f64::from(im.height())/f64::from(p.height));let scale=sx.min(sy);
        let xy=|q:Point|(q.x*sx,q.y*sy);
        let size=(f64::from(im.width().max(im.height()))/1000.).max(1.);
        for s in p.strokes.iter(){let c=color(&s.color);let points=s.points.iter().copied().map(xy).collect::<Vec<_>>();raster_stroke(&mut im,&points,(s.width*scale).max(1.4*size),[c.r(),c.g(),c.b(),(s.opacity.max(0.85)*255.) as u8]);}
        if plan{for m in p.marks.iter(){result_marker(&mut im,m.x*sx,m.y*sy,5.*size,size,if m.edge{[255,174,48,255]}else{[22,184,101,255]});}}
        else{for r in &self.rows{
            let (a,b)=if r.vertical{((r.position*sx,0.),(r.position*sx,f64::from(p.height)*sy))}else{((0.,r.position*sy),(f64::from(p.width)*sx,r.position*sy))};
            let c=if r.vertical{[66,197,255,255]}else{[255,220,72,255]};dashed(&mut im,a,b,size,c);
        }for r in &self.rows{for &h in &r.hits{let(x,y)=if r.vertical{(r.position*sx,h*sy)}else{(h*sx,r.position*sy)};result_marker(&mut im,x,y,4.*size,size,[255,64,64,255]);}}
        for r in &self.rows{let c=if r.vertical{[66,197,255,255]}else{[255,220,72,255]};let (x,y)=if r.vertical{(r.position*sx+8.*size,8.*size)}else{(8.*size,r.position*sy+8.*size)};label_ascii(&mut im,&r.name,x,y,size,c);}}
        let (w,h)=im.dimensions();let mut b=Vec::new();image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b,95).encode_image(&DynamicImage::ImageRgba8(im).to_rgb8()).map_err(|e|e.to_string())?;Ok((b,[w,h]))
    }
    fn export(&mut self,ctx:&egui::Context,kind:&str,plan:bool){
        let Some(p)=&self.p else{return;};
        let base=p.source["vsiName"].as_str().unwrap_or(&p.name);let stem=base.rsplit_once('.').map_or(base,|x|x.0).to_owned();
        if kind=="json"{match self.snapshot().ok_or("画像識別情報がありません".to_owned()).and_then(|v|serde_json::to_vec_pretty(&v).map_err(|e|e.to_string())){Ok(b)=>self.save(ctx,format!("{stem}.manual.json"),b),Err(e)=>self.status=e}return;}
        if plan&&(self.plan_busy||p.plan_stale||p.marks.is_empty()){self.status="求積法：再検出または粒マーカーを追加してください".into();return;}
        #[cfg(not(target_arch="wasm32"))]
        if p.calibration.is_none()&&rfd::MessageDialog::new().set_title("未校正").set_description("未校正です。px単位で出力しますか？ ASTM粒度番号参考値は算出されません。").set_buttons(rfd::MessageButtons::YesNo).set_level(rfd::MessageLevel::Warning).show()!=rfd::MessageDialogResult::Yes{return;}
        let (jpg,size)=match self.annotated(plan){Ok(v)=>v,Err(e)=>{self.status=e;return;}};
        if kind=="jpg"{self.save(ctx,format!("{stem}_測定結果.jpg"),jpg);return;}
        let rows=self.results(plan,size);
        #[cfg(not(target_arch="wasm32"))]
        {
            let tx=self.tx.clone();let ctx=ctx.clone();let kind=kind.to_owned();
            std::thread::spawn(move||{
                let result=(||->Result<Option<String>,String>{
                    let (data,filename,original)=match kind.as_str(){
                        "csv"=>(report::csv_text(&rows).into_bytes(),format!("{stem}_測定結果.csv"),None),
                        "xlsx"=>(new_workbook(&rows,&jpg,size,&stem)?,format!("{stem}_測定結果.xlsx"),None),
                        "append"=>{
                            let Some(path)=rfd::FileDialog::new().add_filter("Excel",&["xlsx"]).pick_file()else{return Ok(None);};
                            if std::fs::metadata(&path).map_err(|e|e.to_string())?.len()>100*1024*1024{return Err("既存XLSXは100MB以下".into());}
                            let b=std::fs::read(&path).map_err(|e|e.to_string())?;
                            let name=path.file_stem().unwrap_or_default().to_string_lossy().trim_end_matches("_追記").to_owned();
                            (graintracer_rust::xlsx_append::append(&b,&rows,&jpg,size,&stem)?,format!("{name}_追記.xlsx"),Some(path))
                        },
                        _=>return Err("未対応出力".into())
                    };
                    let ext=if kind=="csv"{"csv"}else{"xlsx"};
                    let Some(mut path)=rfd::FileDialog::new().add_filter(ext,&[ext]).set_file_name(&filename).save_file()else{return Ok(None);};
                    if path.extension().and_then(|s|s.to_str()).map_or(true,|s|!s.eq_ignore_ascii_case(ext)){path.set_extension(ext);}
                    if let Some(original)=original{if std::fs::canonicalize(&path).ok().is_some_and(|p|std::fs::canonicalize(&original).ok()==Some(p)){return Err("元のExcelは上書きできません。別名で保存してください".into());}}
                    let jpg_path=result_jpg_path(&kind,&path,&stem);
                    if let Some(jpg_path)=&jpg_path{
                        if jpg_path.exists()&&rfd::MessageDialog::new().set_title("JPG上書き確認").set_description(format!("{} を上書きしますか？",jpg_path.display())).set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(None);}
                    }
                    // Excel retains its embedded measurement image but never writes a separate JPG.
                    workspace::write_json(&path,&data)?;
                    if let Some(jpg_path)=jpg_path{
                        workspace::write_json(&jpg_path,&jpg)?;
                        Ok(Some(format!("測定結果 {} と JPG を保存しました",path.display())))
                    }else{
                        Ok(Some(format!("測定結果 {} を保存しました（画像埋め込み済み）",path.display())))
                    }
                })();
                let status=match result{Ok(Some(s))=>s,Ok(None)=>"出力をキャンセルしました".into(),Err(e)=>format!("測定結果出力失敗：{e}")};
                let _=tx.send(Message::Notice(status));ctx.request_repaint();
            });
        }
        #[cfg(target_arch="wasm32")]
        {let result=if kind=="csv"{Ok(report::csv_text(&rows).into_bytes())}else{new_workbook(&rows,&jpg,size,&stem)};match result{Ok(b)=>self.save(ctx,format!("{stem}_測定結果.{kind}"),b),Err(e)=>self.status=e}}
    }

}
#[cfg(not(target_arch="wasm32"))]
fn full_hash<'a>(paths:impl Iterator<Item=&'a std::path::PathBuf>,cancel:&impl Fn()->bool)->Result<String,String>{
    use std::io::Read;
    let mut d=Sha256::new();let mut buf=vec![0;256*1024];
    for path in paths{let mut f=std::fs::File::open(path).map_err(|e|e.to_string())?;loop{if cancel(){return Err("読み込みをキャンセルしました".into());}let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}d.update(&buf[..n]);}}
    Ok(format!("{:x}",d.finalize()))
}
#[cfg(not(target_arch="wasm32"))]
fn read_paths(paths:Vec<std::path::PathBuf>,cancel:&impl Fn()->bool)->Result<Message,String>{
    if cancel(){return Err("読み込みをキャンセルしました".into());}
    let extension=|p:&std::path::Path|p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if paths.iter().all(|p|p.is_dir()||matches!(extension(p).as_str(),"vsi"|"ets")){
        return graintracer_rust::native_vsi::discover_paths(&paths,cancel).map(Message::VsiChoices);
    }
    if paths.len()!=1{return Err("通常画像またはJSONは1ファイルずつ開いてください".into());}
    let path=&paths[0];let name=path.file_name().unwrap_or_default().to_string_lossy().into_owned();let ext=extension(path);
    if ext=="bmp"{
        let source=graintracer_rust::native_image::BmpSource::open(path)?;
        let preview=source.region_cancel(0,0,source.header.width,source.header.height,2400,cancel)?;
        return Ok(Message::Bmp(name,full_hash(std::iter::once(path),cancel)?,source,DynamicImage::ImageRgba8(preview)));
    }
    if matches!(ext.as_str(),"tif"|"tiff"){
        let source=graintracer_rust::native_tiff::TiffSource::open(path)?;
        let preview=source.region_cancel(0,0,source.width,source.height,2400,cancel)?;
        return Ok(Message::Tiff(name,full_hash(std::iter::once(path),cancel)?,source,DynamicImage::ImageRgba8(preview)));
    }
    if !matches!(ext.as_str(),"png"|"jpg"|"jpeg"|"webp"|"json"){return Err("未対応のファイル形式".into());}
    use std::io::Read;
    let mut f=std::fs::File::open(path).map_err(|e|e.to_string())?;
    if f.metadata().map_err(|e|e.to_string())?.len()>128*1024*1024{return Err("ファイルサイズ上限128 MiB".into());}
    let mut b=Vec::new();let mut buf=vec![0;256*1024];
    loop{if cancel(){return Err("読み込みをキャンセルしました".into());}let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}if b.len()+n>128*1024*1024{return Err("ファイルサイズ上限128 MiB".into());}b.extend_from_slice(&buf[..n]);}
    if ext=="json"{Ok(Message::Open(name,b,true))}else{let (p,im)=decode_regular(name,b,cancel)?;Ok(Message::Decoded(p,im))}
}
fn decode_regular(name:String,b:Vec<u8>,cancel:&impl Fn()->bool)->Result<(Project,DynamicImage),String>{
    if cancel(){return Err("読み込みをキャンセルしました".into());}
    let reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
    let(w,h)=reader.into_dimensions().map_err(|e|e.to_string())?;
    if w==0||h==0||u64::from(w)*u64::from(h)>24_000_000{return Err("画像の全体展開上限24MP".into());}
    let mut reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
    let mut limits=image::Limits::default();limits.max_alloc=Some(256*1024*1024);reader.limits(limits);
    let im=reader.decode().map_err(|e|e.to_string())?;
    if cancel(){return Err("読み込みをキャンセルしました".into());}
    let mut p=Project::new(name.clone(),format!("{:x}",Sha256::digest(&b)),w,h);p.source=json!({"name":name,"size":b.len(),"width":w,"height":h,"bitDepth":0,"fingerprint":workspace::fingerprint_bytes(&b,w,h,0)});
    Ok((p,im))
}
fn new_workbook(rows:&[Vec<String>],jpg:&[u8],size:[u32;2],stem:&str)->Result<Vec<u8>,String>{
    let mut book=rust_xlsxwriter::Workbook::new();let ws=book.add_worksheet();ws.set_name("測定結果").map_err(|e|e.to_string())?;
    let widths:Vec<f64>=if rows.first().is_some_and(|r|r.len()==17){vec![14.,18.,18.,18.,27.,18.,18.,20.,23.,23.,36.,20.,18.,32.,16.,20.,20.]}else{vec![16.,23.,18.,18.,27.,22.,24.,18.,18.,23.,23.,36.,18.,18.,24.,18.,22.,30.,20.,20.]};
    for (i,w) in widths.into_iter().enumerate(){ws.set_column_width(i as u16,w).map_err(|e|e.to_string())?;}
    ws.set_zoom(70);
    let base=book.save_to_buffer().map_err(|e|e.to_string())?;
    graintracer_rust::xlsx_append::append(&base,rows,jpg,size,stem)
}
fn raster_stroke(im:&mut RgbaImage,points:&[(f64,f64)],width:f64,c:[u8;4]){
    if points.is_empty(){return;}let(w,h)=im.dimensions();let r=width/2.;
    // Merge row intervals before compositing, so translucent joins are not overdrawn.
    let mut bands=vec![Vec::<(u32,u32)>::new();h as usize];
    let pairs=if points.len()==1{vec![(points[0],points[0])]}else{points.windows(2).map(|p|(p[0],p[1])).collect()};
    for (a,b) in pairs{
        let lo=(a.1.min(b.1)-r-0.5).ceil().max(0.) as u32;let hi=(a.1.max(b.1)+r-0.5).floor().min(f64::from(h-1));
        if hi<lo as f64{continue;}
        for y in lo..=hi as u32{if let Some((l,u))=measure::stroke_interval(a.0,a.1-y as f64-0.5,b.0,b.1-y as f64-0.5,r,w as f64){
            let x0=(l-0.5).ceil().clamp(0.,w as f64) as u32;let x1=(u-0.5).floor().min((w-1) as f64);
            if x1>=x0 as f64{bands[y as usize].push((x0,x1 as u32));}
        }}
    }
    let alpha=f64::from(c[3])/255.;
    for (y,row) in bands.iter_mut().enumerate(){row.sort_unstable();let mut end=None;
        for &(lo,hi) in row.iter(){let start=lo.max(end.map_or(0u32,|v:u32|v.saturating_add(1)));if start<=hi{for x in start..=hi{let p=im.get_pixel_mut(x,y as u32);for k in 0..3{p[k]=(f64::from(p[k])*(1.-alpha)+f64::from(c[k])*alpha).round() as u8;}p[3]=255;}}end=Some(end.map_or(hi,|v|v.max(hi)));}
    }
}
fn result_marker(im:&mut RgbaImage,x:f64,y:f64,r:f64,scale:f64,c:[u8;4]){
    disk(im,x,y,r+1.4*scale,[21,26,33,255]);disk(im,x,y,r+0.65*scale,[255,255,255,255]);disk(im,x,y,(r-0.65*scale).max(0.5),c);
}
fn dashed(im:&mut RgbaImage,a:(f64,f64),b:(f64,f64),size:f64,c:[u8;4]){
    let l=(b.0-a.0).hypot(b.1-a.1);if l<=0.{return;}let p=|d:f64|(a.0+(b.0-a.0)*d/l,a.1+(b.1-a.1)*d/l);
    let mut x=0.;while x<l{let y=(x+8.*size).min(l);line(im,p(x),p(y),3.6*size,[15,20,27,255]);line(im,p(x),p(y),2.*size,c);x+=12.*size;}
}
fn label_ascii(im:&mut RgbaImage,label:&str,x:f64,y:f64,scale:f64,c:[u8;4]){
    let z=scale.round().max(1.) as u32;let width=label.len() as u32*6*z+4*z;let height=11*z;
    let x=(x as u32).min(im.width().saturating_sub(width));let y=(y as u32).min(im.height().saturating_sub(height));
    for yy in y..(y+height).min(im.height()){for xx in x..(x+width).min(im.width()){im.put_pixel(xx,yy,Rgba([18,22,29,255]));}}
    for(i,ch)in label.chars().enumerate(){let rows:[u8;7]=match ch{'H'=>[17,17,17,31,17,17,17],'V'=>[17,17,17,17,17,10,4],'1'=>[4,12,4,4,4,4,14],'2'=>[14,17,1,2,4,8,31],'3'=>[30,1,1,14,1,1,30],_=>[0;7]};
        for(j,bits)in rows.iter().enumerate(){for k in 0..5{if bits&(1<<(4-k))!=0{for dy in 0..z{for dx in 0..z{let px=x+2*z+i as u32*6*z+k*z+dx;let py=y+2*z+j as u32*z+dy;if px<im.width()&&py<im.height(){im.put_pixel(px,py,Rgba(c));}}}}}}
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
        while let Ok(m)=self.rx.try_recv(){let m=match m{Message::Loaded(id,m)=>{if id!=self.load_epoch.load(Ordering::Relaxed){continue;}self.loading=false;*m},other=>other};match m{Message::Loaded(_,_)=>{},Message::PlanProgress(rev,p)=>{if rev==self.revision&&self.plan_busy{self.plan_progress=p;}},Message::Decoded(p,im)=>self.apply_decoded(ctx,p,im),Message::Open(n,b,j)=>self.status=match self.load(ctx,n,b,j){Ok(())=>"読み込み完了".into(),Err(e)=>e},Message::Notice(s)=>self.status=s,
            #[cfg(not(target_arch="wasm32"))]
            Message::Bmp(name,hash,source,preview)=>self.load_bmp(ctx,name,hash,source,preview),
            #[cfg(not(target_arch="wasm32"))] Message::VsiChoices(choices)=>{self.vsi_choices=choices;self.vsi_choice=0;self.open_vsi_choice(ctx);},
            #[cfg(not(target_arch="wasm32"))] Message::Vsi(name,hash,source,preview)=>self.load_vsi(ctx,name,hash,source,preview),
            #[cfg(not(target_arch="wasm32"))] Message::Tiff(name,hash,source,preview)=>self.load_tiff(ctx,name,hash,source,preview),
            Message::Detail(key,result)=>{self.detail_inflight=false;if !self.detail_cancel.load(Ordering::Relaxed)&&self.detail_target.as_ref()==Some(&key){match result{Ok(im)=>{let(w,h)=im.dimensions();let c=egui::ColorImage::from_rgba_unmultiplied([w as usize,h as usize],im.as_raw());#[cfg(not(target_arch="wasm32"))]
                {self.detail_level=self.ets.as_ref().map(|s|s.detail_level(key.rect[2],key.rect[3],2048));}
                self.detail=Some(DetailView{key,texture:ctx.load_texture("detail",c,egui::TextureOptions::LINEAR)});},Err(e)=>{self.detail_failed=Some(key);self.status=format!("詳細表示失敗：{e}");}}}},
            Message::Plan(rev,result)=>{self.plan_busy=false;self.plan_progress=0;if rev==self.revision&&!self.plan_cancel.load(Ordering::Relaxed){match result{Ok(m)=>{self.mark_dirty();{let p=self.p.as_mut().unwrap();p.marks=Arc::new(m);p.plan_stale=false;p.plan_origin="auto".into();p.plan_verified_saved=false;}self.plan_verified=false;self.status="求積法：暫定検出完了（目視確認してください）".into();},Err(e)=>self.status=e}}}}}
        #[cfg(not(target_arch="wasm32"))]
        {let paths=ctx.input(|i|i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect::<Vec<_>>());if !paths.is_empty(){self.start_paths(ctx,paths);}}
        let old_visibility=(self.show_intercepts,self.show_marks);
        let old_ribbon=(self.tab,self.collapsed);
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Z)){self.history(ctx.input(|i|i.modifiers.shift));}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Y)){self.history(true);}
        if ctx.input(|i|i.key_pressed(egui::Key::Escape)){if self.loading{self.cancel_load();}else if self.plan_busy{self.plan_cancel.store(true,Ordering::Relaxed);self.status="求積法をキャンセルしました".into();}else{self.cancel_draft();}}
        if ctx.input(|i|i.key_pressed(egui::Key::Enter))&&self.tool==Tool::Polyline{self.finish();}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::S)){self.export(ctx,"json",false);}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::F1)){self.collapsed=!self.collapsed;}
        if !ctx.wants_keyboard_input(){for(k,t)in [(egui::Key::B,Tool::Free),(egui::Key::P,Tool::Polyline),(egui::Key::L,Tool::Line),(egui::Key::E,Tool::Erase),(egui::Key::M,Tool::Pan),(egui::Key::S,Tool::Select)]{if ctx.input(|i|!i.modifiers.command&&i.key_pressed(k)){self.choose_tool(t);}}}
        egui::TopBottomPanel::top("ribbon").frame(egui::Frame::new().fill(self.ui_prefs.panel()).inner_margin(egui::Margin::symmetric(8,4))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                ui.label(egui::RichText::new("GrainTracer Manual").strong().size(self.ui_prefs.font_size+1.));ui.small("Rust native alpha");
                if ui.button("保存").clicked(){self.export(ctx,"json",false);}
                if ui.button("戻す").clicked(){self.history(false);}
                if ui.button("やり直す").clicked(){self.history(true);}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(format!("ツール：{}",self.tool_name()));});
            });
            ui.separator();
            egui::ScrollArea::horizontal().id_salt("tabs").show(ui,|ui|{
                ui.horizontal(|ui|{let focus_next=self.ribbon_focus;self.ribbon_focus=false;for(t,n)in[(Tab::File,"ファイル"),(Tab::Draw,"描画"),(Tab::Edit,"線の編集"),(Tab::Display,"表示"),(Tab::Quality,"画質調整"),(Tab::Scale,"スケール設定"),(Tab::Intercept,"切片法"),(Tab::Plan,"求積法"),(Tab::Settings,"設定")]{let r=ribbon_tab(ui,n,self.tab==t);if r.clicked(){self.tab=t;self.collapsed=false;r.request_focus();}if r.double_clicked(){self.collapsed=true;}if r.has_focus()&&!focus_next{let tabs=[Tab::File,Tab::Draw,Tab::Edit,Tab::Display,Tab::Quality,Tab::Scale,Tab::Intercept,Tab::Plan,Tab::Settings];let i=tabs.iter().position(|v|*v==t).unwrap_or(0);let next=ui.input(|v|if v.key_pressed(egui::Key::ArrowRight){Some((i+1)%tabs.len())}else if v.key_pressed(egui::Key::ArrowLeft){Some((i+tabs.len()-1)%tabs.len())}else if v.key_pressed(egui::Key::Home){Some(0)}else if v.key_pressed(egui::Key::End){Some(tabs.len()-1)}else{None});if let Some(i)=next{self.tab=tabs[i];self.collapsed=false;ui.memory_mut(|m|m.surrender_focus(r.id));self.ribbon_focus=true;ctx.request_repaint();}}if focus_next&&self.tab==t{r.request_focus();}}if ui.button(if self.collapsed{"リボンを展開"}else{"リボンを折りたたむ"}).clicked(){self.collapsed=!self.collapsed;}});
            });
            if self.loading{ui.horizontal(|ui|{ui.spinner();ui.label("画像／フォルダ読み込み中");if ui.button("読み込みをキャンセル").clicked(){self.cancel_load();}});}
            if self.collapsed{return;}
            ui.separator();
            egui::ScrollArea::horizontal().id_salt("ribbon_controls").show(ui,|ui|{
            ui.set_min_height(58.0);
            match self.tab{
                Tab::File=>{ui.horizontal(|ui|{
                    ribbon_group(ui,"画像を開く",|ui|{
                        if ui.add_enabled(!self.loading,egui::Button::new("画像を開く")).clicked(){self.open(ctx,false);}
                        #[cfg(not(target_arch="wasm32"))]
                        {if ui.add_enabled(!self.loading,egui::Button::new("VSIフォルダを開く")).clicked(){self.open_vsi_folder(ctx);}
                         if !self.vsi_choices.is_empty(){let label=self.vsi_choices.get(self.vsi_choice).map(vsi_choice_label).unwrap_or_default();let previous=self.vsi_choice;
                            egui::ComboBox::from_id_salt("vsi_choice").width(260.).selected_text(label).show_ui(ui,|ui|{for(i,c)in self.vsi_choices.iter().enumerate(){let size=std::fs::metadata(&c.ets).map(|m|format!(" ({:.1} MiB)",m.len() as f64/1048576.)).unwrap_or_default();ui.selectable_value(&mut self.vsi_choice,i,format!("{}{size}",vsi_choice_label(c))).on_hover_text(c.ets.display().to_string());}});
                            if previous!=self.vsi_choice{self.open_vsi_choice(ctx);}if ui.button("選択画像を開く／再試行").clicked(){self.open_vsi_choice(ctx);}
                         }}
                    });ui.separator();
                    ribbon_group(ui,"作業・出力",|ui|{if ui.add_enabled(!self.loading,egui::Button::new("作業を開く（JSON）")).clicked(){self.open(ctx,true);}if ui.button("作業JSON保存").clicked(){self.export(ctx,"json",false);}for (k,n) in [("svg","SVG出力"),("png","合成PNG出力"),("mask","透過PNG出力")]{if ui.add_enabled(self.p.is_some()&&!self.loading,egui::Button::new(n)).clicked(){self.export_boundaries(ctx,k);}}});
                });
                    #[cfg(not(target_arch="wasm32"))]
                    if !self.vsi_choices.is_empty(){let matched=self.vsi_choices.iter().filter(|c|c.vsi.is_some()).count();ui.small(format!("検出画像 {} 件 ｜ 関連付け {} 件 ｜ ETS単体 {} 件",self.vsi_choices.len(),matched,self.vsi_choices.len()-matched));}
                    if let Some(p)=&self.p{ui.small(format!("{} ｜ {:.1} MiB ｜ {} × {} px",p.name,p.source["size"].as_u64().unwrap_or(0) as f64/1048576.,p.width,p.height));}
                },
                Tab::Draw=>{ui.horizontal(|ui|{
                    ribbon_group(ui,"描画ツール",|ui|{for(t,n)in[(Tool::Free,"ペン"),(Tool::Polyline,"折れ線"),(Tool::Line,"直線"),(Tool::Erase,"線を削除"),(Tool::Pan,"移動")]{if ui.selectable_label(self.tool==t,n).clicked(){self.choose_tool(t);}}if ui.add_enabled(self.tool==Tool::Polyline&&self.draft.len()>1,egui::Button::new("折れ線確定")).clicked(){self.finish();}});
                    ui.separator();ribbon_group(ui,"新規線の設定",|ui|{
                        ui.label("色");ui.color_edit_button_srgba(&mut self.color);ui.label("新規線幅（原画像px）");step_f64(ui,&mut self.width,1.,100.,1.);
                        ui.label("線の不透明度");percent_slider(ui,&mut self.opacity);ui.checkbox(&mut self.snap,"端点吸着");
                    });
                });},
                Tab::Edit=>{ui.horizontal(|ui|{
                    if ui.selectable_label(self.tool==Tool::Select,"線を選択").clicked(){self.choose_tool(Tool::Select);}
                    ui.label("既存線幅");step_f64(ui,&mut self.edit_width,1.,100.,1.);ui.label("px");
                    if ui.add_enabled(self.selected.is_some(),egui::Button::new("選択線に適用")).clicked(){self.change_width(false);}
                    if ui.add_enabled(self.p.as_ref().is_some_and(|p|!p.strokes.is_empty()),egui::Button::new("全線に適用")).clicked(){self.change_width(true);}
                    ui.label(self.selected.map(|i|format!("選択中：線 {}",i+1)).unwrap_or("選択なし".into()));
                });ui.small("既存線の太さ");},
                Tab::Display=>{ui.horizontal(|ui|{
                    ribbon_group(ui,"表示倍率",|ui|{if ui.button("全体表示").clicked(){self.fit=true;self.mark_dirty();}if ui.button("原寸").clicked(){let q=(self.view_size/2.-self.offset)/self.zoom;self.zoom=1.;self.offset=self.view_size/2.-q;self.fit=false;self.mark_dirty();}});
                    ui.separator();ribbon_group(ui,"レイヤー表示",|ui|{ui.checkbox(&mut self.show_strokes,"粒界表示").on_hover_text("H長押し：粒界一時非表示");
                    ui.label("画像表示");percent_slider(ui,&mut self.image_alpha);
                    ui.label("粒界全体表示");percent_slider(ui,&mut self.overlay_alpha);});
                });},
                Tab::Quality=>{ui.horizontal(|ui|{
                    ribbon_group(ui,"画像補正（表示のみ）",|ui|{let mut changed=false;
                        ui.label("明度");changed|=slider_i32(ui,&mut self.brightness,-50,50);
                        ui.label("コントラスト");changed|=slider_i32(ui,&mut self.contrast,-50,50);
                        ui.label("彩度");changed|=slider_i32(ui,&mut self.saturation,-100,100);
                        ui.label("シャープネス");changed|=slider_i32(ui,&mut self.sharpness,0,100);
                        if ui.button("画質リセット").clicked(){self.brightness=0;self.contrast=0;self.saturation=0;self.sharpness=0;changed=true;}
                        if changed{self.update_texture(ctx);}
                    });ui.separator();
                    ribbon_group(ui,"線色候補",|ui|{
                        if ui.button("線色を再提案").clicked(){self.update_texture(ctx);}
                        if self.suggestions.is_empty(){ui.small("画像を開くと候補を表示します");}
                        for candidate in &self.suggestions{
                            let c=color(candidate.hex);let (r,response)=ui.allocate_exact_size(Vec2::splat(16.),Sense::click());ui.painter().rect_filled(r,3.,c);
                            if response.on_hover_text(format!("{} {} / スコア {:.2}",candidate.name,candidate.hex,candidate.score)).clicked(){self.color=c;}
                            if ui.button(candidate.name).on_hover_text(candidate.hex).clicked(){self.color=c;}
                        }
                    });
                });},
                Tab::Settings=>{
                    let old=self.ui_prefs;
                    ui.horizontal(|ui|{
                        ui.label("文字サイズ");let mut font=self.ui_prefs.font_size as f64;slider_f64(ui,&mut font,10.,24.,1.);self.ui_prefs.font_size=font as f32;ui.label("pt");
                        ui.separator();ui.label("テーマ");
                        ui.selectable_value(&mut self.ui_prefs.theme,UiTheme::Dark,"ダーク");
                        ui.selectable_value(&mut self.ui_prefs.theme,UiTheme::Light,"ライト");
                        if ui.button("初期設定に戻す").clicked(){self.ui_prefs=UiPreferences::default();}
                    });
                    if old!=self.ui_prefs{
                        self.ui_prefs=self.ui_prefs.normalized();self.ui_prefs.apply(ctx);
                        self.status=match self.ui_prefs.save(){Ok(())=>"表示設定を保存しました".into(),Err(e)=>format!("表示設定の保存失敗：{e}")};
                    }
                    ui.small("文字サイズはGUIのみ変更・画像倍率や測定値には影響しません。設定は次回起動時に復元されます。");
                },
                Tab::Scale=>{ui.horizontal(|ui|{
                    ui.label("X µm/px");step_f64(ui,&mut self.cal[0],0.000000001,1e6,0.001);ui.label("Y µm/px");step_f64(ui,&mut self.cal[1],0.000000001,1e6,0.001);
                    if ui.button("適用").clicked()&&self.cal.iter().all(|v|v.is_finite()&&*v>0.){self.mark_dirty();if let Some(p)=&mut self.p{p.calibration=Some(self.cal);p.cal_label="手動入力".into();}}
                    if ui.button("5×参照値").clicked(){self.mark_dirty();self.cal=[0.684949047;2];if let Some(p)=&mut self.p{p.calibration=Some(self.cal);p.cal_label="5×参照プリセット（撮影条件の一致要確認）".into();}self.status="参照値：同一撮影条件か確認してください".into();}
                    if ui.button("未校正").clicked(){self.mark_dirty();if let Some(p)=&mut self.p{p.calibration=None;}}
                    #[cfg(not(target_arch="wasm32"))]
                    {
                        let auto=self.ets.as_ref().and_then(|s|if s.origin_known&&!s.estimated_size{s.calibration}else{None}).or_else(||self.tiff.as_ref().and_then(|s|s.calibration));
                        if ui.add_enabled(auto.is_some(),egui::Button::new("メタデータ校正")).clicked(){if let Some(c)=auto{self.mark_dirty();self.cal=c;if let Some(p)=&mut self.p{p.calibration=Some(c);p.cal_label=if self.ets.is_some(){"VSIメタデータ".into()}else{"OME-TIFFメタデータ".into()};}}}
                    }
                    ui.separator();if ui.button("スケールバー2点").clicked(){self.choose_tool(Tool::Scale);self.draft.clear();}
                    ui.label("実長");step_f64(ui,&mut self.scale_length,0.000000001,1e9,1.);ui.selectable_value(&mut self.scale_mm,false,"µm");ui.selectable_value(&mut self.scale_mm,true,"mm");
                    if ui.add_enabled(self.tool==Tool::Scale&&self.draft.len()==2,egui::Button::new("校正")).clicked(){let a=self.draft[0];let b=self.draft[1];let d=(a.x-b.x).hypot(a.y-b.y);let len=self.scale_length*if self.scale_mm{1000.0}else{1.0};if d>=1.0&&len.is_finite()&&len>0.0{self.mark_dirty();self.cal=[len/d;2];if let Some(p)=&mut self.p{p.calibration=Some(self.cal);p.cal_label="スケールバー校正".into();}self.choose_tool(Tool::Free);}}
                    if ui.button("取消").clicked(){self.choose_tool(Tool::Free);self.draft.clear();}
                });if let Some(p)=&self.p{ui.small(p.calibration.map(|c|format!("校正：{}（X {} / Y {} µm/px）",p.cal_label,c[0],c[1])).unwrap_or("未校正（pxのみ）".into()));}},
                Tab::Intercept=>{ui.horizontal(|ui|{
                    measurement_visibility_control(ui,&mut self.show_intercepts);let mut tol=self.p.as_ref().map_or(0.,|p|p.tolerance);
                    ui.label("追加統合距離");if step_f64(ui,&mut tol,0.,100.,0.1){if let Some(p)=&mut self.p{p.tolerance=tol;p.overrides=[None;6];}self.mark_dirty();self.recalc();}
                    for(k,n)in [("csv","CSV＋JPG出力"),("xlsx","エクセル出力"),("append","既存エクセルに追記")]{if ui.button(n).clicked(){self.export(ctx,k,false);}}
                    if ui.button("補正リセット").clicked(){if let Some(p)=&mut self.p{p.overrides=[None;6];}self.mark_dirty();}
                });
                let rows=self.actual_rows();let calibrated=self.p.as_ref().and_then(|p|p.calibration).is_some();let cal=self.p.as_ref().and_then(|p|p.calibration).unwrap_or([1.,1.]);
                let fmt=|v:Option<f64>|v.map(|v|format!("{v:.2} {}{}",if calibrated{"µm"}else{"px"},if calibrated{format!(" / M {:.2}",measure::macro_intercept(v))}else{String::new()})).unwrap_or("—".into());
                ui.horizontal(|ui|{for(i,r)in rows.iter().enumerate(){ui.vertical(|ui|{ui.strong(format!("{}：{}",r.name,fmt(measure::mean_intercept(std::slice::from_ref(r),cal))));ui.small(format!("長さ {:.2} {} / 自動 {} / 統合 {}{}",r.length*cal[usize::from(r.vertical)],if calibrated{"µm"}else{"px"},self.rows[i].count,r.merged,if self.rows[i].overlap{" / 重なり"}else{""}));let mut n=r.count;if step_f64(ui,&mut n,0.,1e9,0.5){if let Some(p)=&mut self.p{p.overrides[i]=Some(n);}self.mark_dirty();}});}});
                ui.label(format!("全方向 {} ｜ 横 {} ｜ 縦 {}",fmt(measure::mean_intercept(&rows,cal)),fmt(measure::mean_intercept(rows.get(..3).unwrap_or(&[]),cal)),fmt(measure::mean_intercept(rows.get(3..).unwrap_or(&[]),cal))));if !rows.is_empty(){let count=rows.iter().map(|r|r.count).sum::<f64>();ui.small(if rows.iter().any(|r|r.overlap){"測定線と粒界の重なりあり。補正交点数を入力してください。"}else if count<50.{"合計50交点未満。三重点・接触・未トレース粒界を目視確認してください。"}else{"自動交点は幾何学的集計です。目視確認してください。"});}
                },
                Tab::Plan=>{ui.horizontal(|ui|{ui.checkbox(&mut self.show_marks,"粒マーカー表示");if self.plan_busy{ui.add(egui::ProgressBar::new(self.plan_progress as f32/100.).desired_width(110.).show_percentage());if ui.button("計算をキャンセル").clicked(){self.plan_cancel.store(true,Ordering::Relaxed);self.status="求積法をキャンセルしました".into();}}if ui.add_enabled(!self.plan_busy,egui::Button::new("画像全体から粒を検出")).clicked(){self.auto_plan(ctx);}for(t,n)in[(Tool::Inside,"内部粒 +1"),(Tool::Edge,"境界粒 +0.5"),(Tool::RemoveMark,"マーカー削除")]{if ui.selectable_label(self.tool==t,n).clicked(){self.choose_tool(t);self.show_marks=true;}}
                    if ui.button("計数終了").clicked(){self.choose_tool(Tool::Free);}
                    if ui.button("リセット").clicked(){self.mark_dirty();if let Some(p)=&mut self.p{p.marks=Arc::new(vec![]);p.plan_stale=false;p.plan_origin="manual".into();p.plan_verified_saved=false;}self.revision=self.revision.wrapping_add(1);self.plan_verified=false;}
                    if ui.add_enabled(!self.plan_busy&&self.p.as_ref().is_some_and(|p|!p.marks.is_empty()&&!p.plan_stale),egui::Button::new("目視確認済みにする")).clicked(){self.plan_verified=true;if let Some(p)=&mut self.p{p.plan_verified_saved=true;}self.mark_dirty();self.choose_tool(Tool::Free);}
                    for(k,n)in[("csv","CSV＋JPG出力"),("xlsx","エクセル出力"),("append","既存エクセルに追記")]{if ui.button(n).clicked(){self.export(ctx,k,true);}}
                });if let Some(p)=&self.p{let m=report::plan_metrics(p.width,p.height,p.marks.iter().filter(|m|!m.edge).count(),p.marks.iter().filter(|m|m.edge).count(),p.calibration.map(|c|report::Calibration{x:c[0],y:c[1]}));ui.label(format!("内部 {} ｜ 境界 {} ｜ 換算粒数 {} ｜ 平均粒径 {} ｜ {}",m.inside,m.edge,m.effective,if p.plan_stale{"—".into()}else{m.ecd.map(|v|format!("{v:.2}")).unwrap_or("—".into())},if p.plan_stale{"粒界変更あり：再検出してください"}else if self.plan_verified{"確認済み"}else{"未確認"}));let unit=if p.calibration.is_some(){"µm"}else{"px"};ui.small(format!("測定面積 {:.2} {unit}² ｜ 平均粒面積 {} {unit}² ｜ 粒数密度 {} 個/mm² ｜ 参考 M {}",m.area,if p.plan_stale{"—".into()}else{m.avg.map(|v|format!("{v:.2}")).unwrap_or("—".into())},if p.plan_stale{"—".into()}else{m.density.map(|v|format!("{v:.2}")).unwrap_or("—".into())},if p.plan_stale{"—".into()}else{m.m.map(|v|format!("{v:.2}")).unwrap_or("—".into())}));}},
            }
            });
        });
        egui::TopBottomPanel::bottom("status").frame(egui::Frame::new().fill(self.ui_prefs.panel()).inner_margin(egui::Margin::symmetric(8,4))).show(ctx,|ui|{ui.horizontal(|ui|{ui.label(&self.status);ui.separator();ui.label(&self.save_state);});if let Some(p)=&self.p{ui.horizontal(|ui|{ui.label(format!("{} × {} px | {} strokes | {:.0}% | {}",p.width,p.height,p.strokes.len(),self.zoom*100.,if p.calibration.is_some(){"校正済み"}else{"未校正 (px)"}));ui.separator();ui.label(if self.detail_inflight{"詳細画像取得中".into()}else if self.detail.is_some(){self.detail_level.map(|n|format!("詳細表示 L{n}")).unwrap_or("詳細表示".into())}else{"プレビュー表示".into()});if self.detail_inflight&&!self.loading&&ui.small_button("詳細取得を中断").clicked(){self.detail_cancel.store(true,Ordering::Relaxed);self.detail_failed=self.detail_target.clone();self.status="詳細画像取得を中断しました".into();}#[cfg(not(target_arch="wasm32"))] if let Some(s)=&self.ets{ui.label(format!("{} ｜ {}レベル ｜ {:.1} MiB",s.compression_name(),s.level_count(),s.file_size() as f64/1048576.));}});}});
        egui::CentralPanel::default().frame(egui::Frame::new().fill(self.ui_prefs.canvas())).show(ctx,|ui|{
            let (rect,response)=ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.)),Sense::click_and_drag());self.view_size=rect.size();
            let Some(p)=&self.p else{ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,"画像ファイルを開いてください\n元画像は変更されません",egui::FontId::proportional(self.ui_prefs.font_size),self.ui_prefs.hint());return;};let (w,h)=(p.width as f32,p.height as f32);
            if self.fit{self.zoom=(rect.width()/w).min(rect.height()/h)*0.96;self.offset=rect.size()/2.-Vec2::new(w,h)*self.zoom/2.;self.fit=false;}
            let old_view=(self.zoom,self.offset);
            if response.hovered(){let scroll=ctx.input(|i|i.smooth_scroll_delta.y);if scroll!=0.{let old=self.zoom;self.zoom=(self.zoom*(scroll*0.002).exp()).clamp(0.0001,32.);if let Some(pos)=ctx.input(|i|i.pointer.hover_pos()){let local=pos-rect.min;self.offset=local-(local-self.offset)*(self.zoom/old);}}}
            if response.dragged_by(egui::PointerButton::Middle)||(self.tool==Tool::Pan&&response.dragged_by(egui::PointerButton::Primary)){self.offset+=ctx.input(|i|i.pointer.delta());}
            if old_view!=(self.zoom,self.offset){self.mark_dirty();}
            #[cfg(not(target_arch="wasm32"))]
            self.request_detail(ctx,rect);
            let Some(p)=&self.p else{return;};
            let origin=rect.min+self.offset;let zoom=self.zoom;let screen=|p:Point|origin+Vec2::new(p.x as f32,p.y as f32)*zoom;
            let world=|p:Pos2|{let v=(p-origin)/zoom;Point{x:f64::from(v.x),y:f64::from(v.y)}};
            let ir=Rect::from_min_size(origin,Vec2::new(w,h)*zoom);let painter=ui.painter().with_clip_rect(rect.intersect(ir));
            if let Some(t)=&self.texture{painter.image(t.id(),ir,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),rgba(Color32::WHITE,self.image_alpha));}
            if let Some(d)=&self.detail{if d.key.hash==p.hash&&d.key.quality==[self.brightness,self.contrast,self.saturation,self.sharpness]{
                let [x,y,w,h]=d.key.rect;let r=Rect::from_min_size(screen(Point{x:x as f64,y:y as f64}),Vec2::new(w as f32*zoom,h as f32*zoom));
                // Paint the viewport background behind detail to preserve image opacity instead of layering two translucent textures.
                painter.rect_filled(r,0.,self.ui_prefs.canvas());
                painter.image(d.texture.id(),r,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),rgba(Color32::WHITE,self.image_alpha));
            }}
            if self.show_strokes&&!ctx.input(|i|i.key_down(egui::Key::H)){
                for(i,s)in p.strokes.iter().enumerate(){let selected=self.selected==Some(i);let pen=egui::Stroke::new((s.width as f32*zoom).max(0.5)+if selected{2.0}else{0.0},rgba(if selected{Color32::LIGHT_BLUE}else{color(&s.color)},s.opacity*self.overlay_alpha));let points=s.points.iter().copied().map(screen).collect::<Vec<_>>();if points.windows(2).any(|q|Rect::from_two_pos(q[0],q[1]).expand(pen.width).intersects(rect)){stroke_path(&painter,&points,pen);}}
            }
            let draft_pen=if self.tool==Tool::Scale{egui::Stroke::new(2.0_f32,Color32::from_rgb(0,255,179))}else{egui::Stroke::new((self.width as f32*zoom).max(0.5),rgba(self.color,self.opacity*self.overlay_alpha))};
            if !ctx.input(|i|i.key_down(egui::Key::H))&&(self.show_strokes||self.tool==Tool::Scale){
                let mut points=self.draft.iter().copied().map(screen).collect::<Vec<_>>();
                if matches!(self.tool,Tool::Polyline|Tool::Line)||(self.tool==Tool::Scale&&self.draft.len()==1){
                    if let Some(last)=self.draft.last(){if let Some(pos)=response.hover_pos(){
                        let q=world(pos);let q=Point{x:q.x.clamp(0.,f64::from(p.width)),y:q.y.clamp(0.,f64::from(p.height))};
                        let end=if self.tool==Tool::Scale{q}else{self.snap_point(q)};
                        let _=last;points.push(screen(end));
                    }}
                }
                stroke_path(&painter,&points,draft_pen);
            }
            if self.show_intercepts{for r in &self.rows{let(a,b)=if r.vertical{(Point{x:r.position,y:0.},Point{x:r.position,y:f64::from(p.height)})}else{(Point{x:0.,y:r.position},Point{x:f64::from(p.width),y:r.position})};painter.line_segment([screen(a),screen(b)],egui::Stroke::new(1.5_f32,if r.vertical{Color32::from_rgb(66,197,255)}else{Color32::from_rgb(255,220,72)}));for &h in &r.hits{let q=if r.vertical{Point{x:r.position,y:h}}else{Point{x:h,y:r.position}};painter.circle_filled(screen(q),3.,Color32::from_rgb(255,64,64));painter.circle_stroke(screen(q),3.,egui::Stroke::new(1.0_f32,Color32::WHITE));}}}
            if self.show_marks&&!p.plan_stale{for m in p.marks.iter(){painter.circle_filled(screen(Point{x:m.x,y:m.y}),4.,if m.edge{Color32::GOLD}else{Color32::GREEN});}}
            if self.tool==Tool::Free&&!self.loading{
                if response.drag_started_by(egui::PointerButton::Primary){self.draft.clear();if let Some(pos)=response.interact_pointer_pos(){let q=world(pos);if self.p.as_ref().is_some_and(|p|p.in_bounds(q)){self.draft.push(self.snap_point(q));}}}
                if response.dragged_by(egui::PointerButton::Primary){if let Some(pos)=response.interact_pointer_pos(){let q=world(pos);if !self.draft.is_empty()&&self.p.as_ref().is_some_and(|p|p.in_bounds(q))&&self.draft.last().is_some_and(|a|(a.x-q.x).hypot(a.y-q.y)>0.3){self.draft.push(q);}}}
                if response.drag_stopped_by(egui::PointerButton::Primary){if let Some(q)=self.draft.last().copied(){let snap=self.snap_point(q);if let Some(last)=self.draft.last_mut(){*last=snap;}}self.finish();self.draft.clear();}
            }
            if !self.loading&&response.clicked_by(egui::PointerButton::Primary){if let Some(pos)=response.interact_pointer_pos(){self.click(world(pos));}}
            if !self.loading&&response.clicked_by(egui::PointerButton::Secondary)&&self.tool==Tool::Polyline{self.finish();}
        });
        if old_visibility!=(self.show_intercepts,self.show_marks)&&self.p.is_some(){self.mark_dirty();}if old_ribbon!=(self.tab,self.collapsed){self.ui_prefs.tab=self.tab;self.ui_prefs.collapsed=self.collapsed;let _=self.ui_prefs.save();}
        let prefs=self.brush_preferences();if prefs!=self.last_prefs{self.last_prefs=prefs.clone();if self.p.is_some(){self.mark_dirty();}
            #[cfg(not(target_arch="wasm32"))]
            if let Ok(path)=UiPreferences::path(){if let Ok(b)=serde_json::to_vec(&prefs){let _=workspace::write_json(&path.with_file_name("brush-settings.json"),&b);}}
        }
        if self.dirty{let wait=std::time::Duration::from_millis(400);let elapsed=self.changed_at.elapsed();if elapsed>=wait{self.flush_autosave();}else{ctx.request_repaint_after(wait-elapsed);}}
    }
}
impl Drop for App{fn drop(&mut self){self.load_epoch.fetch_add(1,Ordering::Relaxed);self.detail_cancel.store(true,Ordering::Relaxed);self.plan_cancel.store(true,Ordering::Relaxed);self.flush_autosave();}}
#[cfg(not(target_arch="wasm32"))]
fn run_app()->eframe::Result<()>{
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1280.0,900.0]).with_min_inner_size([760.0,500.0]),..Default::default()};
    eframe::run_native("GrainTracer Manual — Rust",options,Box::new(|cc|{
        let mut app=App::new();app.ui_prefs.apply(&cc.egui_ctx);app.tab=app.ui_prefs.tab;app.collapsed=app.ui_prefs.collapsed;
        if let Ok(path)=UiPreferences::path(){if let Ok(b)=std::fs::read(path.with_file_name("brush-settings.json")){if let Ok(v)=serde_json::from_slice::<Value>(&b){app.restore_brush(&v);}}}app.last_prefs=app.brush_preferences();
        #[cfg(target_os="windows")]
        {
            let dir=std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(||"C:\\Windows".into())).join("Fonts");
            for filename in ["meiryo.ttc","YuGothR.ttc","msgothic.ttc"]{if let Ok(bytes)=std::fs::read(dir.join(filename)){
                let mut fonts=egui::FontDefinitions::default();fonts.font_data.insert("Japanese system".into(),egui::FontData::from_owned(bytes).into());
                for family in [egui::FontFamily::Proportional,egui::FontFamily::Monospace]{fonts.families.entry(family).or_default().push("Japanese system".into());}
                cc.egui_ctx.set_fonts(fonts);break;
            }}
        }
        Ok(Box::new(app))
    }))
}
#[cfg(not(target_arch="wasm32"))]
fn main(){
    if let Err(e)=run_app(){
        rfd::MessageDialog::new().set_title("GrainTracer Manual 起動エラー").set_description(e.to_string()).set_level(rfd::MessageLevel::Error).show();
    }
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

#[cfg(test)]mod native_ui_tests{
 use super::*;
 #[test]fn old_ui_settings_and_ribbon_roundtrip(){
    let p:UiPreferences=serde_json::from_str(r#"{"font_size":16,"theme":"Light"}"#).unwrap();
    assert!(p.tab==Tab::File&&!p.collapsed);assert_eq!(p.font_size,16.);
    let p=UiPreferences{tab:Tab::Intercept,collapsed:true,..p};
    let q:UiPreferences=serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    assert!(q.tab==Tab::Intercept&&q.collapsed);
 }
 #[test]fn cancel_invalidates_old_load_token(){
    let mut a=App::new();let first=a.begin_load();a.cancel_load();
    assert_ne!(a.load_epoch.load(Ordering::Relaxed),first);assert!(!a.loading);
    let second=a.begin_load();assert_ne!(first,second);assert!(a.loading);
    a.cancel_load();
 }
 #[test]fn regular_image_decode_cancelled_before_io(){
    assert!(decode_regular("test.png".into(),vec![],&||true).is_err());
 }

 #[test]fn percentage_is_integer_and_bounded(){
    assert_eq!(percent_value(1.),100);assert_eq!(percent_value(0.5),50);
    assert_eq!(percent_value(0.),0);assert_eq!(percent_value(0.456),46);
    assert_eq!(percent_value(-1.),0);assert_eq!(percent_value(2.),100);
 }
 #[test]fn only_csv_saves_separate_jpg(){
    let p=std::path::Path::new("report.xlsx");
    assert_eq!(result_jpg_path("xlsx",p,"sample"),None);
    assert_eq!(result_jpg_path("append",p,"sample"),None);
    assert_eq!(result_jpg_path("csv",p,"sample"),Some(std::path::PathBuf::from("sample_測定結果.jpg")));
 }
 #[test]fn polyline_vertex_undo_redo(){
    let mut a=App::new();a.p=Some(Project::new("test.bmp".into(),"id".into(),100,100));a.tool=Tool::Polyline;a.snap=false;
    for p in [Point{x:10.,y:10.},Point{x:20.,y:20.},Point{x:30.,y:20.}]{a.click(p);}
    a.finish();assert_eq!(a.p.as_ref().unwrap().strokes.len(),1);a.history(false);
    assert_eq!(a.p.as_ref().unwrap().strokes.len(),0);assert_eq!(a.draft.len(),2);a.history(true);assert_eq!(a.p.as_ref().unwrap().strokes.len(),1);
    a.dirty=false;
 }
 #[test]fn legacy_workspace_roundtrip(){
    let mut a=App::new();let mut p=Project::new("test.bmp".into(),"oldhash".into(),100,100);
    p.source=json!({"name":"test.bmp","fingerprint":"test","width":100,"height":100});p.calibration=Some([0.5,0.6]);p.cal_label="手動入力".into();p.plan_stale=true;
    Arc::make_mut(&mut p.marks).push(Mark{x:20.,y:30.,edge:true});
    Arc::make_mut(&mut p.strokes).push(Stroke{points:vec![Point{x:10.,y:10.},Point{x:20.,y:20.}],width:3.,color:"#ff3030".into(),opacity:0.8});
    a.p=Some(p);let v=a.snapshot().unwrap();assert_eq!(v["format"],"graintracer-manual");
    a.restore_workspace(&serde_json::to_vec(&v).unwrap()).unwrap();let p=a.p.as_ref().unwrap();assert_eq!(p.strokes.len(),1);assert!(p.plan_stale);assert_eq!(p.calibration,Some([0.5,0.6]));
    a.dirty=false;
 }
 #[test]fn round_join_raster_is_connected(){
    let mut im=RgbaImage::from_pixel(64,64,Rgba([0,0,0,255]));
    raster_stroke(&mut im,&[(10.,10.),(32.,32.),(55.,12.)],10.,[100,200,0,128]);
    let p=im.get_pixel(32,31);assert!((49..=51).contains(&p[0]));assert!((99..=101).contains(&p[1]));
 }
}
