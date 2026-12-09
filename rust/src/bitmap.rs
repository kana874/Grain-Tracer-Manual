use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
#[derive(Clone,Debug)]
pub struct BmpHeader {
    pub width:u32,pub height:u32,pub signed_height:i32,pub top_down:bool,pub bit_depth:u16,
    pub bytes_per_pixel:u16,pub compression:u32,pub compression_name:&'static str,
    pub pixel_offset:u32,pub row_stride:u64,pub dib_size:u32,pub declared_file_size:u32,
    pub actual_file_size:u64,pub expected_pixel_bytes:u64,
}
pub fn bmp_header(b:&[u8],file_size:u64)->Result<BmpHeader,String>{
    if b.len()<54{return Err("BMPヘッダーが短すぎます。".into());}
    if &b[0..2]!=b"BM"{return Err("BMP形式ではありません。先頭シグネチャ BM を確認できません。".into());}
    let u32le=|i:usize|u32::from_le_bytes(b[i..i+4].try_into().unwrap());
    let u16le=|i:usize|u16::from_le_bytes(b[i..i+2].try_into().unwrap());
    let declared_file_size=u32le(2);let pixel_offset=u32le(10);let dib_size=u32le(14);
    if dib_size<40{return Err(format!("未対応のDIBヘッダーです ({dib_size} bytes)。"));}
    let width=u32le(18) as i32;let signed_height=u32le(22) as i32;
    let planes=u16le(26);let bit_depth=u16le(28);let compression=u32le(30);
    if planes!=1{return Err(format!("未対応のBMP planes値です: {planes}"));}
    if width<=0||signed_height==0{return Err(format!("不正な画像サイズです: {width} x {signed_height}"));}
    if bit_depth!=24&&bit_depth!=32{return Err(format!("現在は24-bit / 32-bit BMPのみ対応しています。入力: {bit_depth}-bit"));}
    if compression!=0{return Err(format!("現在は非圧縮BMP (BI_RGB) のみ対応しています。compression={compression}"));}
    let width=width as u32;let height=signed_height.unsigned_abs();
    let row_stride=(u64::from(bit_depth)*u64::from(width)+31)/32*4;
    let expected_pixel_bytes=row_stride.checked_mul(u64::from(height)).ok_or("BMPの画素領域が大きすぎます")?;
    if expected_pixel_bytes.checked_add(u64::from(pixel_offset)).map_or(true,|n|n>file_size){return Err("BMPの画素領域がファイルサイズを超えています。破損または未対応形式の可能性があります。".into());}
    Ok(BmpHeader{width,height,signed_height,top_down:signed_height<0,bit_depth,bytes_per_pixel:bit_depth/8,compression,compression_name:"BI_RGB (非圧縮)",pixel_offset,row_stride,dib_size,declared_file_size,actual_file_size:file_size,expected_pixel_bytes})
}
/// Sample a source row at pixel centers exactly as the legacy preview code.
/// format: 0=BGR/BGRX; 1=RGB; 2=gray; 3=white-is-zero gray.
pub fn sample_row(src:&[u8],dst:&mut [u8],w:u32,channels:u32,format:u32)->Result<(),&'static str>{
    let w=w as usize;let channels=channels as usize;
    if w==0||dst.is_empty()||dst.len()%4!=0||w.checked_mul(channels).map_or(true,|n|n>src.len())||
       !matches!((format,channels),(0,3)|(0,4)|(1,3)|(2,1)|(3,1)){return Err("画像行のデータ範囲が不正です");}
    let n=dst.len()/4;
    for (i,p) in dst.chunks_exact_mut(4).enumerate(){
        let sx=((i as f64+0.5)*w as f64/n as f64).floor() as usize;
        let j=sx.min(w-1)*channels;
        let rgb=match format{0=>[src[j+2],src[j+1],src[j]],1=>[src[j],src[j+1],src[j+2]],2=>[src[j];3],_=>[255-src[j];3]};
        p[..3].copy_from_slice(&rgb);p[3]=255;
    }Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bgrx_alpha_ignored(){let mut d=[0;8];sample_row(&[1,2,3,0,4,5,6,99],&mut d,2,4,0).unwrap();assert_eq!(d,[3,2,1,255,6,5,4,255]);}
    #[test]fn gray_invert(){let mut d=[0;4];sample_row(&[10,20],&mut d,2,1,3).unwrap();assert_eq!(d,[235,235,235,255]);}
}
