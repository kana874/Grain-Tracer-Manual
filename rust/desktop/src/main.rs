use include_dir::{include_dir,Dir};
use tiny_http::{Header,Method,Response,Server,StatusCode};
static DIST:Dir<'_>=include_dir!("$CARGO_MANIFEST_DIR/../dist");
fn main()->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    let server=Server::http("127.0.0.1:18193").map_err(|e|format!("Cannot bind local port 18193 (close another GrainTracer Rust instance): {e}"))?;
    let addr=server.server_addr().to_ip().ok_or("Not a TCP address")?;
    let url=format!("http://{addr}/");
    println!("GrainTracer Manual Rust: {url}");
    println!("Keep this console open while using GrainTracer. Close it to stop the local server.");
    if let Err(e)=webbrowser::open(&url){eprintln!("Open {url} manually: {e}");}
    let expected=addr.to_string();
    for request in server.incoming_requests(){
        // Only serve bundled read-only assets, never local user files.
        let host=request.headers().iter().find(|h|h.field.equiv("Host")).map(|h|h.value.as_str()).unwrap_or("");
        if host!=expected||!matches!(request.method(),&Method::Get|&Method::Head){
            let _=request.respond(Response::empty(StatusCode(403)));continue;
        }
        let path=request.url().split('?').next().unwrap_or("/").trim_start_matches('/');
        let path=if path.is_empty(){"index.html"}else{path};
        if path.split('/').any(|p|p==".."||p==".")||path.contains('%')||path.contains('\\'){
            let _=request.respond(Response::empty(StatusCode(404)));continue;
        }
        let Some(file)=DIST.get_file(path) else{let _=request.respond(Response::empty(StatusCode(404)));continue;};
        let mime=if path.ends_with(".wasm"){"application/wasm"}else if path.ends_with(".js"){"text/javascript; charset=utf-8"}else if path.ends_with(".html"){"text/html; charset=utf-8"}else if path.ends_with(".css"){"text/css; charset=utf-8"}else{"application/octet-stream"};
        let response=Response::from_data(file.contents()).with_header(Header::from_bytes("Content-Type",mime).unwrap()).with_header(Header::from_bytes("X-Content-Type-Options","nosniff").unwrap()).with_header(Header::from_bytes("Cache-Control","no-store").unwrap());
        let _=request.respond(response);
    }
    Ok(())
}
