use sha2::{Digest,Sha256};
use std::{io::{Read,Seek,SeekFrom},path::Path};
pub fn fingerprint_reader<R:Read+Seek>(r:&mut R,size:u64,w:u32,h:u32,depth:u32)->Result<String,String>{
 let mut d=Sha256::new();d.update(format!("{size}|{w}|{h}|{depth}"));
 let n=65536u64;for start in [0,(size/2).saturating_sub(n/2),size.saturating_sub(n)]{
  let mut b=vec![0;size.saturating_sub(start).min(n) as usize];r.seek(SeekFrom::Start(start)).and_then(|_|r.read_exact(&mut b)).map_err(|e|e.to_string())?;d.update(&b);
 }Ok(format!("{:x}",d.finalize()))
}
pub fn fingerprint_bytes(b:&[u8],w:u32,h:u32,depth:u32)->String{
 fingerprint_reader(&mut std::io::Cursor::new(b),b.len() as u64,w,h,depth).expect("memory reader")
}
pub fn fingerprint_file(p:&Path,w:u32,h:u32,depth:u32)->Result<String,String>{
 let mut f=std::fs::File::open(p).map_err(|e|e.to_string())?;let size=f.metadata().map_err(|e|e.to_string())?.len();fingerprint_reader(&mut f,size,w,h,depth)
}
pub fn write_json(path:&Path,bytes:&[u8])->Result<(),String>{
 if let Some(p)=path.parent(){std::fs::create_dir_all(p).map_err(|e|e.to_string())?;}
 let tmp=path.with_extension(format!("{}.tmp",std::process::id()));std::fs::write(&tmp,bytes).map_err(|e|e.to_string())?;
 std::fs::rename(&tmp,path).map_err(|e|e.to_string())
}
#[cfg(test)]mod tests{use super::*;#[test]fn small_sample_repeated(){let b=b"abc";let mut d=Sha256::new();d.update(b"3|2|3|24abcabcabc");assert_eq!(fingerprint_bytes(b,2,3,24),format!("{:x}",d.finalize()));}}
