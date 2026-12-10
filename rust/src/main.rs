#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
use graintracer_rust::{measure,pixels,report};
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
enum Message{ Open(String,Vec<u8>,bool), Notice(String), Plan(u64,Result<Vec<Mark>,String>),
    #[cfg(not(target_arch="wasm32"))] Bmp(String,String,graintracer_rust::native_image::BmpSource,DynamicImage),
    #[cfg(not(target_arch="wasm32"))] VsiChoices(Vec<graintracer_rust::native_vsi::Choice>),
    #[cfg(not(target_arch="wasm32"))] Vsi(String,String,graintracer_rust::native_vsi::EtsSource,DynamicImage),
    #[cfg(not(target_arch="wasm32"))] Tiff(String,String,graintracer_rust::native_tiff::TiffSource,DynamicImage),
    Detail(DetailKey,Result<RgbaImage,String>)
}
#[derive(Clone,Copy,PartialEq)]enum Tool{Free,Polyline,Line,Erase,Pan,Select,Inside,Edge,RemoveMark,Scale}
#[derive(Clone,Copy,PartialEq)]enum Tab{File,Draw,Edit,Display,Quality,Scale,Intercept,Plan,Settings}
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]
enum UiTheme{Dark,Light}
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]
#[serde(default)]
struct UiPreferences{font_size:f32,theme:UiTheme}
impl Default for UiPreferences{
    fn default()->Self{Self{font_size:14.0,theme:UiTheme::Dark}}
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
        for (kind,n) in [(egui::TextStyle::Body,size),(egui::TextStyle::Button,size),(egui::TextStyle::Small,(size-2.).max(8.)),(egui::TextStyle::Heading,size+4.),(egui::TextStyle::Monospace,size)]{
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
    zoom:f32, offset:Vec2, fit:bool, draft:Vec<Point>, undo:Vec<(Project,Vec<Point>)>,redo:Vec<(Project,Vec<Point>)>,
    width:f64,color:Color32,opacity:f64,show_strokes:bool,show_intercepts:bool,show_marks:bool,
    cal:[f64;2],scale_length:f64,brightness:i32,contrast:i32,saturation:i32,sharpness:i32,rows:Vec<Intercept>,status:String,
    selected:Option<usize>,edit_width:f64,snap:bool,image_alpha:f64,overlay_alpha:f64,collapsed:bool,
    revision:u64,plan_busy:bool,plan_verified:bool,scale_mm:bool,
    ui_prefs:UiPreferences, suggestions:Vec<pixels::Suggestion>,
    detail:Option<DetailView>,detail_target:Option<DetailKey>,detail_inflight:bool,detail_failed:Option<DetailKey>,detail_changed:std::time::Instant,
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
        Self{p:None,image:None,texture:None,#[cfg(not(target_arch="wasm32"))]bmp:None,#[cfg(not(target_arch="wasm32"))]ets:None,#[cfg(not(target_arch="wasm32"))]tiff:None,#[cfg(not(target_arch="wasm32"))]vsi_choices:vec![],#[cfg(not(target_arch="wasm32"))]vsi_choice:0,tx,rx,tab:Tab::File,tool:Tool::Free,zoom:1.,offset:Vec2::ZERO,fit:true,draft:vec![],undo:vec![],redo:vec![],width:3.,color:Color32::from_rgb(255,48,48),opacity:1.,show_strokes:true,show_intercepts:false,show_marks:false,cal:[1.,1.],scale_length:100.,brightness:0,contrast:0,saturation:0,sharpness:0,rows:vec![],status:"準備完了：画像ファイルを選択してください".into(),selected:None,edit_width:3.,snap:true,image_alpha:1.,overlay_alpha:1.,collapsed:false,revision:0,plan_busy:false,plan_verified:false,scale_mm:false,ui_prefs:UiPreferences::load(),suggestions:vec![],detail:None,detail_target:None,detail_inflight:false,detail_failed:None,detail_changed:std::time::Instant::now()}
    }
    fn open(&self,ctx:&egui::Context,json:bool){
        let tx=self.tx.clone();let ctx=ctx.clone();
        #[cfg(not(target_arch="wasm32"))]
        std::thread::spawn(move||{
            let d=if json{rfd::FileDialog::new().add_filter("JSON",&["json"])}else{rfd::FileDialog::new().add_filter("Image",&["bmp","png","jpg","jpeg","tif","tiff","webp","vsi","ets"])};
            if let Some(path)=d.pick_file(){
                let name=path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if !json&&path.extension().is_some_and(|e|matches!(e.to_string_lossy().to_lowercase().as_str(),"vsi"|"ets")){
                    let result=graintracer_rust::native_vsi::discover(&path).map(Message::VsiChoices).unwrap_or_else(Message::Notice);let _=tx.send(result);ctx.request_repaint();return;
                }
                if !json&&path.extension().is_some_and(|e|matches!(e.to_string_lossy().to_lowercase().as_str(),"tif"|"tiff")){
                    let result=(||->Result<Message,String>{
                        use std::io::Read;
                        let source=graintracer_rust::native_tiff::TiffSource::open(&path)?;let preview=source.preview(2400)?;
                        let mut f=std::fs::File::open(&path).map_err(|e|e.to_string())?;let mut d=Sha256::new();let mut buf=vec![0u8;256*1024];
                        loop{let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}d.update(&buf[..n]);}
                        Ok(Message::Tiff(name,format!("{:x}",d.finalize()),source,DynamicImage::ImageRgba8(preview)))
                    })();
                    let _=tx.send(result.unwrap_or_else(Message::Notice));ctx.request_repaint();return;
                }
                if !json&&path.extension().is_some_and(|e|e.to_string_lossy().eq_ignore_ascii_case("bmp")){
                    let result=(||->Result<Message,String>{
                        use std::io::Read;
                        let source=graintracer_rust::native_image::BmpSource::open(&path)?;
                        let preview=source.preview(2400)?;
                        let mut f=std::fs::File::open(&path).map_err(|e|e.to_string())?;
                        let mut digest=Sha256::new();let mut buf=vec![0u8;256*1024];
                        loop{let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}digest.update(&buf[..n]);}
                        Ok(Message::Bmp(name,format!("{:x}",digest.finalize()),source,DynamicImage::ImageRgba8(preview)))
                    })();
                    let _=tx.send(result.unwrap_or_else(Message::Notice));ctx.request_repaint();return;
                }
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
    #[cfg(not(target_arch="wasm32"))]
    fn open_vsi_folder(&self,ctx:&egui::Context){
        let tx=self.tx.clone();let ctx=ctx.clone();std::thread::spawn(move||{
            if let Some(path)=rfd::FileDialog::new().pick_folder(){
                let result=graintracer_rust::native_vsi::discover(&path).map(Message::VsiChoices).unwrap_or_else(Message::Notice);
                let _=tx.send(result);ctx.request_repaint();
            }
        });
    }
    #[cfg(not(target_arch="wasm32"))]
    fn open_vsi_choice(&mut self,ctx:&egui::Context){
        let Some(choice)=self.vsi_choices.get(self.vsi_choice).cloned()else{return;};
        let tx=self.tx.clone();let ctx=ctx.clone();self.status="VSI / ETS 読み込み中…".into();
        std::thread::spawn(move||{
            let result=(||->Result<Message,String>{
                use std::io::Read;
                let source=graintracer_rust::native_vsi::EtsSource::open(&choice)?;
                let preview=source.preview(2400)?;
                let mut digest=Sha256::new();
                for path in std::iter::once(&choice.ets).chain(choice.vsi.iter()){
                    let mut f=std::fs::File::open(path).map_err(|e|e.to_string())?;
                    let mut buf=vec![0u8;256*1024];loop{let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}digest.update(&buf[..n]);}
                }
                let name=if let Some(vsi)=&choice.vsi{format!("{}_stack{}_{}",vsi.file_stem().unwrap_or_default().to_string_lossy(),choice.stack.unwrap_or(0),choice.ets.file_name().unwrap_or_default().to_string_lossy())}else{choice.ets.file_name().unwrap_or_default().to_string_lossy().into_owned()};
                Ok(Message::Vsi(name,format!("{:x}",digest.finalize()),source,DynamicImage::ImageRgba8(preview)))
            })();let _=tx.send(result.unwrap_or_else(Message::Notice));ctx.request_repaint();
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
            self.cal=p.calibration.unwrap_or([1.,1.]);self.p=Some(p);self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.recalc();return Ok(());
        }
        let reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
        let(w,h)=reader.into_dimensions().map_err(|e|e.to_string())?;
        if w==0||h==0||u64::from(w)*u64::from(h)>24_000_000{return Err("Image exceeds 24 MP alpha full-decode limit; tiled reader not ported".into());}
        let mut reader=image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e|e.to_string())?;
        let mut limits=image::Limits::default();limits.max_alloc=Some(256*1024*1024);reader.limits(limits);
        let im=reader.decode().map_err(|e|e.to_string())?;
        self.p=Some(Project::new(name,format!("{:x}",Sha256::digest(&b)),w,h));
        self.image=Some(im);
        #[cfg(not(target_arch="wasm32"))]
        {self.bmp=None;self.ets=None;self.tiff=None;}
        self.cal=[1.,1.];self.undo.clear();self.redo.clear();self.draft.clear();self.rows.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();Ok(())
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_bmp(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_image::BmpSource,preview:DynamicImage){
        self.p=Some(Project::new(name,hash,source.header.width,source.header.height));
        self.bmp=Some(source);self.ets=None;self.tiff=None;self.image=Some(preview);self.cal=[1.,1.];self.undo.clear();self.redo.clear();self.draft.clear();
        self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();
        self.status="BMP読み込み完了（部分読み込み）".into();
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_vsi(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_vsi::EtsSource,preview:DynamicImage){
        let mut p=Project::new(name,hash,source.width,source.height);
        // Do not apply metadata calibration if source geometry is uncertain.
        p.calibration=if source.origin_known&&!source.estimated_size{source.calibration}else{None};
        self.cal=p.calibration.unwrap_or([1.,1.]);
        self.status=format!("VSI / ETS 読み込み完了 ｜ {} ｜ {}",if source.estimated_size{"寸法推定・要確認"}else{"寸法取得済み"},if source.origin_known{"原点取得済み"}else{"原点未検証"});
        self.p=Some(p);self.bmp=None;self.tiff=None;self.ets=Some(source);self.image=Some(preview);
        self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;self.update_texture(ctx);self.recalc();
    }
    #[cfg(not(target_arch="wasm32"))]
    fn load_tiff(&mut self,ctx:&egui::Context,name:String,hash:String,source:graintracer_rust::native_tiff::TiffSource,preview:DynamicImage){
        let mut p=Project::new(name,hash,source.width,source.height);p.calibration=source.calibration;
        self.cal=p.calibration.unwrap_or([1.,1.]);self.p=Some(p);self.bmp=None;self.ets=None;self.tiff=Some(source);self.image=Some(preview);
        self.undo.clear();self.redo.clear();self.draft.clear();self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.fit=true;
        self.update_texture(ctx);self.recalc();self.status="TIFF読み込み完了（部分読み込み）".into();
    }
    #[cfg(not(target_arch="wasm32"))]
    fn request_detail(&mut self,ctx:&egui::Context,rect:Rect){
        let Some(p)=&self.p else{return;};let Some(im)=&self.image else{return;};
        let needed=(self.bmp.is_some()||self.ets.is_some()||self.tiff.is_some())&&self.zoom>1.15*(im.width() as f32/p.width as f32).min(im.height() as f32/p.height as f32);
        if !needed{self.detail=None;self.detail_target=None;return;}
        let x=(-self.offset.x/self.zoom).floor().clamp(0.,p.width as f32) as u32;
        let y=(-self.offset.y/self.zoom).floor().clamp(0.,p.height as f32) as u32;
        let right=((rect.width()-self.offset.x)/self.zoom).ceil().clamp(0.,p.width as f32) as u32;
        let bottom=((rect.height()-self.offset.y)/self.zoom).ceil().clamp(0.,p.height as f32) as u32;
        if right<=x||bottom<=y{return;}
        let key=DetailKey{hash:p.hash.clone(),rect:[x,y,right-x,bottom-y],quality:[self.brightness,self.contrast,self.saturation,self.sharpness]};
        if self.detail_target.as_ref()!=Some(&key){self.detail_target=Some(key.clone());self.detail_changed=std::time::Instant::now();}
        if self.detail_inflight||self.detail.as_ref().is_some_and(|d|d.key==key)||self.detail_failed.as_ref()==Some(&key){return;}
        let delay=std::time::Duration::from_millis(120);let elapsed=self.detail_changed.elapsed();
        if elapsed<delay{ctx.request_repaint_after(delay-elapsed);return;}
        let (bmp,ets,tiff)=(self.bmp.clone(),self.ets.clone(),self.tiff.clone());let tx=self.tx.clone();let ctx=ctx.clone();
        self.detail_inflight=true;
        std::thread::spawn(move||{
            let [x,y,w,h]=key.rect;
            let result=(||->Result<RgbaImage,String>{
                let mut im=if let Some(s)=ets{s.region(x,y,w,h,2048)?}else if let Some(s)=bmp{s.region(x,y,w,h,2048)?}else if let Some(s)=tiff{s.region(x,y,w,h,2048)?}else{return Err("詳細画像なし".into());};
                let(w,h)=im.dimensions();let [b,c,s,k]=key.quality;pixels::adjust(im.as_mut(),w,h,b as f64,c as f64,s as f64,k as f64).map_err(str::to_owned)?;Ok(im)
            })();let _=tx.send(Message::Detail(key,result));ctx.request_repaint();
        });
    }
    fn update_texture(&mut self,ctx:&egui::Context){
        self.suggestions.clear();self.detail=None;self.detail_target=None;self.detail_failed=None;
        if let Some(im)=&self.image{
            let mut preview=im.thumbnail(2400,2400).to_rgba8();
            let (w,h)=preview.dimensions();let _=pixels::adjust(preview.as_mut(),w,h,self.brightness as f64,self.contrast as f64,self.saturation as f64,self.sharpness as f64);
            self.suggestions=pixels::recommend(preview.as_raw());
            let c=egui::ColorImage::from_rgba_unmultiplied([preview.width() as usize,preview.height() as usize],preview.as_raw());
            self.texture=Some(ctx.load_texture("preview",c,egui::TextureOptions::LINEAR));
        }
    }
    fn checkpoint(&mut self){if let Some(p)=&self.p{self.undo.push((p.clone(),self.draft.clone()));if self.undo.len()>100{self.undo.remove(0);}self.redo.clear();}}
    fn history(&mut self,redo:bool){
        let (from,to)=if redo{(&mut self.redo,&mut self.undo)}else{(&mut self.undo,&mut self.redo)};
        if let Some((p,d))=from.pop(){if let Some(old)=self.p.replace(p){to.push((old,std::mem::replace(&mut self.draft,d)));}self.cal=self.p.as_ref().and_then(|p|p.calibration).unwrap_or([1.,1.]);self.selected=None;self.revision=self.revision.wrapping_add(1);self.plan_verified=false;self.recalc();}
    }
    fn invalidate(&mut self){self.revision=self.revision.wrapping_add(1);self.plan_verified=false;if let Some(p)=&mut self.p{p.marks.clear();p.overrides=[None;6];}self.recalc();}
    fn recalc(&mut self){self.rows=self.p.as_ref().map(|p|measure::intercepts(&p.strokes,p.width,p.height,p.tolerance)).unwrap_or_default();}
    fn finish(&mut self){if self.draft.len()<2{return;}self.checkpoint();if let Some(p)=&mut self.p{p.strokes.push(Stroke{points:std::mem::take(&mut self.draft),width:self.width,color:hex(self.color),opacity:self.opacity});}self.invalidate();}
    fn actual_rows(&self)->Vec<Intercept>{
        let mut rows=self.rows.clone();if let Some(p)=&self.p{for (i,r) in rows.iter_mut().enumerate(){if let Some(n)=p.overrides[i]{r.count=n;r.overlap=false;}}}rows
    }
    fn auto_plan(&mut self,ctx:&egui::Context){
        if self.plan_busy{return;}
        if let Some(p)=&self.p{
            if p.strokes.is_empty(){return;}
            let trace=p.strokes.clone();let(w,h)=(p.width,p.height);let rev=self.revision;
            let tx=self.tx.clone();let ctx=ctx.clone();
            self.plan_busy=true;self.show_marks=true;self.plan_verified=false;self.status="求積法：原画像走査中…".into();
            #[cfg(not(target_arch="wasm32"))]
            std::thread::spawn(move||{let _=tx.send(Message::Plan(rev,measure::plan_components(&trace,w,h)));ctx.request_repaint();});
            #[cfg(target_arch="wasm32")]
            {let _=tx.send(Message::Plan(rev,measure::plan_components(&trace,w,h)));ctx.request_repaint();}
        }
    }
    fn snap_point(&self,q:Point)->Point{
        if !self.snap{return q;}
        let mut best=q;let mut d=10.0/f64::from(self.zoom);
        if let Some(p)=&self.p{for s in &p.strokes{for a in [s.points.first(),s.points.last()].into_iter().flatten(){let n=(q.x-a.x).hypot(q.y-a.y);if n<d{d=n;best=*a;}}}}best
    }
    fn choose_tool(&mut self,t:Tool){if self.tool!=t{self.draft.clear();self.tool=t;}}
    fn change_width(&mut self,all:bool){
        if self.p.is_none(){return;}
        if !all && self.selected.is_none(){return;}
        self.checkpoint();
        if let Some(p)=&mut self.p{for(i,s)in p.strokes.iter_mut().enumerate(){if all||self.selected==Some(i){s.width=self.edit_width.clamp(1.,100.);}}}
        self.invalidate();
    }
    fn tool_name(&self)->&'static str{match self.tool{Tool::Free=>"ペン",Tool::Polyline=>"折れ線",Tool::Line=>"直線",Tool::Erase=>"線を削除",Tool::Pan=>"移動",Tool::Select=>"線を選択",Tool::Inside=>"内部粒 +1",Tool::Edge=>"境界粒 +0.5",Tool::RemoveMark=>"マーカー削除",Tool::Scale=>"スケールバー2点"}}
    fn click(&mut self,q:Point){
        if !self.p.as_ref().is_some_and(|p|p.in_bounds(q)){return;}
        match self.tool{
            Tool::Polyline|Tool::Line=>{let q=self.snap_point(q);self.checkpoint();self.draft.push(q);if self.tool==Tool::Line&&self.draft.len()==2{self.finish();}},
            Tool::Erase=>{let p=self.p.as_ref().unwrap();let hit=p.strokes.iter().rposition(|s|s.points.windows(2).any(|v|distance(q,v[0],v[1])<=s.width/2.+8./f64::from(self.zoom)));if let Some(i)=hit{self.checkpoint();self.p.as_mut().unwrap().strokes.remove(i);self.selected=None;self.invalidate();}},
            Tool::Select=>{let p=self.p.as_ref().unwrap();self.selected=p.strokes.iter().rposition(|s|s.points.windows(2).any(|v|distance(q,v[0],v[1])<=s.width/2.+8./f64::from(self.zoom)));if let Some(i)=self.selected{self.edit_width=p.strokes[i].width;}},
            Tool::Inside|Tool::Edge=>{self.checkpoint();self.revision=self.revision.wrapping_add(1);self.plan_verified=false;let edge=self.tool==Tool::Edge;let marks=&mut self.p.as_mut().unwrap().marks;if let Some(m)=marks.iter_mut().find(|m|(m.x-q.x).hypot(m.y-q.y)<6./f64::from(self.zoom)){m.edge=edge;}else{marks.push(Mark{x:q.x,y:q.y,edge});}},
            Tool::RemoveMark=>{let hit=self.p.as_ref().unwrap().marks.iter().position(|m|(m.x-q.x).hypot(m.y-q.y)<10./f64::from(self.zoom));if let Some(i)=hit{self.checkpoint();self.p.as_mut().unwrap().marks.remove(i);self.revision=self.revision.wrapping_add(1);self.plan_verified=false;}},
            Tool::Scale=>{if self.draft.len()>=2{self.draft.clear();}self.draft.push(q);},
            Tool::Pan|Tool::Free=>{}
        }
    }
    fn results(&self,plan:bool)->Vec<Vec<String>>{
        let Some(p)=&self.p else{return vec![];};let cal=p.calibration.unwrap_or([1.,1.]);let unit=if p.calibration.is_some(){"µm"}else{"px"};
        let f=|v:Option<f64>|v.map(|x|x.to_string()).unwrap_or_default();
        if plan{
            let inside=p.marks.iter().filter(|m|!m.edge).count();let edge=p.marks.len()-inside;
            let metrics=report::plan_metrics(p.width,p.height,inside,edge,p.calibration.map(|c|report::Calibration{x:c[0],y:c[1]}));
            let (n,area,m)=(metrics.effective,metrics.area,metrics.m);
            return vec![vec!["内側粒数".into(),"端部粒数".into(),"換算粒数".into(),format!("測定面積 [{unit}²]"),format!("平均粒径 [{unit}]"),"ASTM参考M".into(),"測定方式".into()],
            vec![inside.to_string(),edge.to_string(),n.to_string(),area.to_string(),f(metrics.ecd),f(m),"求積法（暫定）".into()]];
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
        let p=self.p.as_ref().ok_or("No image")?;
        #[cfg(not(target_arch="wasm32"))]
        let mut im=if let Some(ets)=&self.ets{ets.preview(4096)?}else if let Some(bmp)=&self.bmp{bmp.preview(4096)?}else if let Some(tiff)=&self.tiff{tiff.preview(4096)?}else{self.image.as_ref().ok_or("No image")?.thumbnail(4096,4096).to_rgba8()};
        #[cfg(target_arch="wasm32")]
        let mut im=self.image.as_ref().ok_or("No image")?.thumbnail(4096,4096).to_rgba8();
        let(w,h)=im.dimensions();pixels::adjust(im.as_mut(),w,h,self.brightness as f64,self.contrast as f64,self.saturation as f64,self.sharpness as f64).map_err(str::to_owned)?;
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
            "csv"=>Ok(report::csv_text(&rows).into_bytes()),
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
        while let Ok(m)=self.rx.try_recv(){match m{Message::Open(n,b,j)=>self.status=match self.load(ctx,n,b,j){Ok(())=>"読み込み完了".into(),Err(e)=>e},Message::Notice(s)=>self.status=s,
            #[cfg(not(target_arch="wasm32"))]
            Message::Bmp(name,hash,source,preview)=>self.load_bmp(ctx,name,hash,source,preview),
            #[cfg(not(target_arch="wasm32"))] Message::VsiChoices(choices)=>{self.vsi_choices=choices;self.vsi_choice=0;self.open_vsi_choice(ctx);},
            #[cfg(not(target_arch="wasm32"))] Message::Vsi(name,hash,source,preview)=>self.load_vsi(ctx,name,hash,source,preview),
            #[cfg(not(target_arch="wasm32"))] Message::Tiff(name,hash,source,preview)=>self.load_tiff(ctx,name,hash,source,preview),
            Message::Detail(key,result)=>{self.detail_inflight=false;if self.detail_target.as_ref()==Some(&key){match result{Ok(im)=>{let(w,h)=im.dimensions();let c=egui::ColorImage::from_rgba_unmultiplied([w as usize,h as usize],im.as_raw());self.detail=Some(DetailView{key,texture:ctx.load_texture("detail",c,egui::TextureOptions::LINEAR)});},Err(e)=>{self.detail_failed=Some(key);self.status=format!("詳細表示失敗：{e}");}}}},
            Message::Plan(rev,result)=>{self.plan_busy=false;if rev==self.revision{match result{Ok(m)=>{self.checkpoint();self.p.as_mut().unwrap().marks=m;self.status="求積法：暫定検出完了（目視確認してください）".into();},Err(e)=>self.status=e}}}}}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Z)){self.history(false);}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Y)){self.history(true);}
        if ctx.input(|i|i.key_pressed(egui::Key::Escape)){self.draft.clear();}
        if ctx.input(|i|i.key_pressed(egui::Key::Enter))&&self.tool==Tool::Polyline{self.finish();}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::S)){self.export(ctx,"json",false);}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::F1)){self.collapsed=!self.collapsed;}
        if !ctx.wants_keyboard_input(){for(k,t)in [(egui::Key::B,Tool::Free),(egui::Key::P,Tool::Polyline),(egui::Key::L,Tool::Line),(egui::Key::E,Tool::Erase),(egui::Key::M,Tool::Pan),(egui::Key::S,Tool::Select)]{if ctx.input(|i|!i.modifiers.command&&i.key_pressed(k)){self.choose_tool(t);}}}
        egui::TopBottomPanel::top("ribbon").frame(egui::Frame::new().fill(self.ui_prefs.panel()).inner_margin(egui::Margin::symmetric(8,4))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                ui.heading("GrainTracer Manual");ui.small("Rust native alpha");
                if ui.button("保存").clicked(){self.export(ctx,"json",false);}
                if ui.button("戻す").clicked(){self.history(false);}
                if ui.button("やり直す").clicked(){self.history(true);}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(format!("ツール：{}",self.tool_name()));});
            });
            ui.separator();
            egui::ScrollArea::horizontal().id_salt("tabs").show(ui,|ui|{
                ui.horizontal(|ui|{for(t,n)in[(Tab::File,"ファイル"),(Tab::Draw,"描画"),(Tab::Edit,"線の編集"),(Tab::Display,"表示"),(Tab::Quality,"画質調整"),(Tab::Scale,"スケール設定"),(Tab::Intercept,"切片法"),(Tab::Plan,"求積法"),(Tab::Settings,"設定")]{ui.selectable_value(&mut self.tab,t,n);}if ui.button(if self.collapsed{"リボンを展開"}else{"リボンを折りたたむ"}).clicked(){self.collapsed=!self.collapsed;}});
            });
            if self.collapsed{return;}
            ui.separator();
            egui::ScrollArea::horizontal().id_salt("ribbon_controls").show(ui,|ui|{
            ui.set_min_height(58.0);
            match self.tab{
                Tab::File=>{ui.horizontal(|ui|{if ui.button("画像を開く").clicked(){self.open(ctx,false);}if ui.button("作業を開く（JSON）").clicked(){self.open(ctx,true);}if ui.button("作業JSON保存").clicked(){self.export(ctx,"json",false);}ui.label("BMP / PNG / JPEG / TIFF / WebP / VSI / ETS");});
                    #[cfg(not(target_arch="wasm32"))]
                    ui.horizontal(|ui|{if ui.button("VSIフォルダを開く").clicked(){self.open_vsi_folder(ctx);}if !self.vsi_choices.is_empty(){let label=self.vsi_choices.get(self.vsi_choice).map(vsi_choice_label).unwrap_or_default();egui::ComboBox::from_id_salt("vsi_choice").selected_text(label).show_ui(ui,|ui|{for(i,c)in self.vsi_choices.iter().enumerate(){ui.selectable_value(&mut self.vsi_choice,i,vsi_choice_label(c)).on_hover_text(c.ets.display().to_string());}});if ui.button("選択画像を開く／再試行").clicked(){self.open_vsi_choice(ctx);}}});
                    ui.small("画像を開く・作業保存 ｜ VSIは関連するETSフォルダが必要");},
                Tab::Draw=>{ui.horizontal(|ui|{for(t,n)in[(Tool::Free,"ペン"),(Tool::Polyline,"折れ線"),(Tool::Line,"直線"),(Tool::Erase,"線を削除"),(Tool::Pan,"移動")]{if ui.selectable_label(self.tool==t,n).clicked(){self.choose_tool(t);}}if ui.button("折れ線確定").clicked(){self.finish();}ui.separator();ui.label("色");ui.color_edit_button_srgba(&mut self.color);ui.label("新規線幅（原画像px）");step_f64(ui,&mut self.width,1.,100.,1.);ui.label("線の不透明度");slider_f64(ui,&mut self.opacity,0.,1.,0.01);ui.checkbox(&mut self.snap,"端点吸着");});ui.small("描画ツール・新規線の設定");},
                Tab::Edit=>{ui.horizontal(|ui|{
                    if ui.selectable_label(self.tool==Tool::Select,"線を選択").clicked(){self.choose_tool(Tool::Select);}
                    ui.label("既存線幅");step_f64(ui,&mut self.edit_width,1.,100.,1.);ui.label("px");
                    if ui.add_enabled(self.selected.is_some(),egui::Button::new("選択線に適用")).clicked(){self.change_width(false);}
                    if ui.add_enabled(self.p.as_ref().is_some_and(|p|!p.strokes.is_empty()),egui::Button::new("全線に適用")).clicked(){self.change_width(true);}
                    ui.label(self.selected.map(|i|format!("選択中：線 {}",i+1)).unwrap_or("選択なし".into()));
                });ui.small("既存線の太さ");},
                Tab::Display=>{ui.horizontal(|ui|{if ui.button("全体表示").clicked(){self.fit=true;}if ui.button("原寸").clicked(){self.zoom=1.;self.offset=Vec2::ZERO;self.fit=false;}ui.separator();ui.checkbox(&mut self.show_strokes,"粒界表示");ui.label("画像表示");slider_f64(ui,&mut self.image_alpha,0.,1.,0.01);ui.label("粒界全体表示");slider_f64(ui,&mut self.overlay_alpha,0.,1.,0.01);});ui.small("表示倍率・レイヤー表示（H長押し：粒界一時非表示）");},
                Tab::Quality=>{ui.horizontal(|ui|{let mut changed=false;
                    ui.label("明度");changed|=slider_i32(ui,&mut self.brightness,-50,50);
                    ui.label("コントラスト");changed|=slider_i32(ui,&mut self.contrast,-50,50);
                    ui.label("彩度");changed|=slider_i32(ui,&mut self.saturation,-100,100);
                    ui.label("シャープネス");changed|=slider_i32(ui,&mut self.sharpness,0,100);
                    if ui.button("画質リセット").clicked(){self.brightness=0;self.contrast=0;self.saturation=0;self.sharpness=0;changed=true;}
                    if changed{self.update_texture(ctx);}
                });
                ui.horizontal(|ui|{
                    if ui.button("線色を再提案").clicked(){self.update_texture(ctx);}
                    ui.label("線色候補");
                    if self.suggestions.is_empty(){ui.small("画像を開くと候補を表示します");}
                    for candidate in &self.suggestions{
                        let c=color(candidate.hex);
                        let (r,response)=ui.allocate_exact_size(Vec2::splat(self.ui_prefs.font_size+6.),Sense::click());
                        ui.painter().rect_filled(r,3.,c);
                        if response.on_hover_text(format!("{} {} / スコア {:.2}",candidate.name,candidate.hex,candidate.score)).clicked(){self.color=c;}
                        if ui.button(candidate.name).on_hover_text(candidate.hex).clicked(){self.color=c;}
                    }
                });ui.small("画像補正（表示のみ）・線色候補");},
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
                    if ui.button("適用").clicked()&&self.cal.iter().all(|v|v.is_finite()&&*v>0.){self.checkpoint();if let Some(p)=&mut self.p{p.calibration=Some(self.cal);}}
                    if ui.button("5×参照値").clicked(){self.checkpoint();self.cal=[0.684949047;2];if let Some(p)=&mut self.p{p.calibration=Some(self.cal);}self.status="参照値：同一撮影条件か確認してください".into();}
                    if ui.button("未校正").clicked(){self.checkpoint();if let Some(p)=&mut self.p{p.calibration=None;}}
                    ui.separator();if ui.button("スケールバー2点").clicked(){self.choose_tool(Tool::Scale);self.draft.clear();}
                    ui.label("実長");step_f64(ui,&mut self.scale_length,0.000000001,1e9,1.);ui.selectable_value(&mut self.scale_mm,false,"µm");ui.selectable_value(&mut self.scale_mm,true,"mm");
                    if ui.add_enabled(self.tool==Tool::Scale&&self.draft.len()==2,egui::Button::new("校正")).clicked(){let a=self.draft[0];let b=self.draft[1];let d=(a.x-b.x).hypot(a.y-b.y);let len=self.scale_length*if self.scale_mm{1000.0}else{1.0};if d>=1.0&&len.is_finite()&&len>0.0{self.checkpoint();self.cal=[len/d;2];if let Some(p)=&mut self.p{p.calibration=Some(self.cal);}self.choose_tool(Tool::Free);}}
                    if ui.button("取消").clicked(){self.choose_tool(Tool::Free);self.draft.clear();}
                });ui.small(if self.p.as_ref().and_then(|p|p.calibration).is_some(){"校正済み"}else{"未校正（pxのみ）"});},
                Tab::Intercept=>{ui.horizontal(|ui|{
                    ui.checkbox(&mut self.show_intercepts,"測定線・交点表示");let mut tol=self.p.as_ref().map_or(0.,|p|p.tolerance);
                    ui.label("追加統合距離");if step_f64(ui,&mut tol,0.,100.,0.5){if let Some(p)=&mut self.p{p.tolerance=tol;p.overrides=[None;6];}self.recalc();}
                    for(k,n)in [("csv","CSV出力"),("jpg","JPG出力"),("xlsx","XLSX新規出力")]{if ui.button(n).clicked(){self.export(ctx,k,false);}}
                    if ui.button("補正リセット").clicked(){if let Some(p)=&mut self.p{p.overrides=[None;6];}}
                });
                let rows=self.actual_rows();let cal=self.p.as_ref().and_then(|p|p.calibration).unwrap_or([1.,1.]);
                ui.horizontal(|ui|{for(i,r)in rows.iter().enumerate(){ui.vertical(|ui|{ui.strong(format!("{}：{}",r.name,measure::mean_intercept(std::slice::from_ref(r),cal).map(|v|format!("{v:.2}")).unwrap_or("—".into())));let mut n=r.count;if step_f64(ui,&mut n,0.,1e9,0.5){if let Some(p)=&mut self.p{p.overrides[i]=Some(n);}}});}});
                ui.label(format!("全方向 {} ｜ 横 {} ｜ 縦 {}",measure::mean_intercept(&rows,cal).map(|v|format!("{v:.2}")).unwrap_or("—".into()),measure::mean_intercept(rows.get(..3).unwrap_or(&[]),cal).map(|v|format!("{v:.2}")).unwrap_or("—".into()),measure::mean_intercept(rows.get(3..).unwrap_or(&[]),cal).map(|v|format!("{v:.2}")).unwrap_or("—".into())));
                },
                Tab::Plan=>{ui.horizontal(|ui|{ui.checkbox(&mut self.show_marks,"粒マーカー表示");if ui.add_enabled(!self.plan_busy,egui::Button::new("画像全体から粒を検出")).clicked(){self.auto_plan(ctx);}for(t,n)in[(Tool::Inside,"内部粒 +1"),(Tool::Edge,"境界粒 +0.5"),(Tool::RemoveMark,"マーカー削除")]{if ui.selectable_label(self.tool==t,n).clicked(){self.choose_tool(t);self.show_marks=true;}}
                    if ui.button("計数終了").clicked(){self.choose_tool(Tool::Free);}
                    if ui.button("リセット").clicked(){self.checkpoint();if let Some(p)=&mut self.p{p.marks.clear();}self.revision=self.revision.wrapping_add(1);self.plan_verified=false;}
                    if ui.add_enabled(!self.plan_busy&&self.p.as_ref().is_some_and(|p|!p.marks.is_empty()),egui::Button::new("目視確認済みにする")).clicked(){self.plan_verified=true;self.choose_tool(Tool::Free);}
                    for(k,n)in[("csv","CSV出力"),("jpg","JPG出力"),("xlsx","XLSX新規出力")]{if ui.button(n).clicked(){self.export(ctx,k,true);}}
                });if let Some(p)=&self.p{let m=report::plan_metrics(p.width,p.height,p.marks.iter().filter(|m|!m.edge).count(),p.marks.iter().filter(|m|m.edge).count(),p.calibration.map(|c|report::Calibration{x:c[0],y:c[1]}));ui.label(format!("内部 {} ｜ 境界 {} ｜ 換算粒数 {} ｜ 平均粒径 {} ｜ {}",m.inside,m.edge,m.effective,m.ecd.map(|v|format!("{v:.2}")).unwrap_or("—".into()),if self.plan_verified{"確認済み"}else{"未確認"}));}},
            }
            });
        });
        egui::TopBottomPanel::bottom("status").frame(egui::Frame::new().fill(self.ui_prefs.panel()).inner_margin(egui::Margin::symmetric(8,4))).show(ctx,|ui|{ui.label(&self.status);if let Some(p)=&self.p{ui.label(format!("{} × {} px | {} strokes | {:.0}% | {}",p.width,p.height,p.strokes.len(),self.zoom*100.,if p.calibration.is_some(){"校正済み"}else{"未校正 (px)"}));}});
        egui::CentralPanel::default().frame(egui::Frame::new().fill(self.ui_prefs.canvas())).show(ctx,|ui|{
            let (rect,response)=ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.)),Sense::click_and_drag());
            let Some(p)=&self.p else{ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,"画像ファイルを開いてください\n元画像は変更されません",egui::FontId::proportional(self.ui_prefs.font_size),self.ui_prefs.hint());return;};let (w,h)=(p.width as f32,p.height as f32);
            if self.fit{self.zoom=(rect.width()/w).min(rect.height()/h)*0.96;self.offset=rect.size()/2.-Vec2::new(w,h)*self.zoom/2.;self.fit=false;}
            if response.hovered(){let scroll=ctx.input(|i|i.smooth_scroll_delta.y);if scroll!=0.{let old=self.zoom;self.zoom=(self.zoom*(scroll*0.002).exp()).clamp(0.0001,32.);if let Some(pos)=ctx.input(|i|i.pointer.hover_pos()){let local=pos-rect.min;self.offset=local-(local-self.offset)*(self.zoom/old);}}}
            if response.dragged_by(egui::PointerButton::Middle)||(self.tool==Tool::Pan&&response.dragged_by(egui::PointerButton::Primary)){self.offset+=ctx.input(|i|i.pointer.delta());}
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
            if self.show_marks{for m in &p.marks{painter.circle_filled(screen(Point{x:m.x,y:m.y}),4.,if m.edge{Color32::GOLD}else{Color32::GREEN});}}
            if self.tool==Tool::Free{
                if response.drag_started_by(egui::PointerButton::Primary){self.draft.clear();if let Some(pos)=response.interact_pointer_pos(){let q=world(pos);if self.p.as_ref().is_some_and(|p|p.in_bounds(q)){self.draft.push(self.snap_point(q));}}}
                if response.dragged_by(egui::PointerButton::Primary){if let Some(pos)=response.interact_pointer_pos(){let q=world(pos);if !self.draft.is_empty()&&self.p.as_ref().is_some_and(|p|p.in_bounds(q))&&self.draft.last().is_some_and(|a|(a.x-q.x).hypot(a.y-q.y)>0.3){self.draft.push(q);}}}
                if response.drag_stopped_by(egui::PointerButton::Primary){if let Some(q)=self.draft.last().copied(){let snap=self.snap_point(q);if let Some(last)=self.draft.last_mut(){*last=snap;}}self.finish();self.draft.clear();}
            }
            if response.clicked_by(egui::PointerButton::Primary){if let Some(pos)=response.interact_pointer_pos(){self.click(world(pos));}}
            if response.clicked_by(egui::PointerButton::Secondary)&&self.tool==Tool::Polyline{self.finish();}
        });
    }
}
#[cfg(not(target_arch="wasm32"))]
fn run_app()->eframe::Result<()>{
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1280.0,900.0]).with_min_inner_size([760.0,500.0]),..Default::default()};
    eframe::run_native("GrainTracer Manual — Rust",options,Box::new(|cc|{
        let app=App::new();app.ui_prefs.apply(&cc.egui_ctx);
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
