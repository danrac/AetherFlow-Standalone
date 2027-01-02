//! Explicit lossy review transport. Color finishing and integer sample
//! packing remain native GPU operations. CPU work is solely the JPEG codec and
//! removal of a verified opaque alpha channel. No new render authorization,
//! scene mutation, pixel resampling, or exact validation receipt.
use crate::{error,Result,gpu_output::{AlphaMode,AlphaZeroRgb,ByteOrder,OutputFormat,OutputOptions,PackedPixels,TransferEncoding}};
use std::sync::atomic::{AtomicBool,Ordering};

pub(crate) fn validate(divisor:u32,quality:u8)->Result<()> {
    if !matches!(divisor,1|2|4)||!matches!(quality,70|80|90){
        return Err(error("INVALID_ARGUMENTS","fastReview","Choose Full/Half/Quarter and JPEG quality 70, 80 or 90"));
    }
    Ok(())
}

const MAX_PIXELS:u64=2_097_152;
const MAX_BYTES:usize=2*1024*1024;
fn check(cancelled:&AtomicBool)->Result<()> {
    if cancelled.load(Ordering::Acquire){Err(error("CANCELLED","fastReview","JPEG preview cancelled"))}else{Ok(())}
}
pub(crate) fn encode(frame:&crate::gpu_frame::GpuFrame,tone:crate::color_finishing::ToneMapping,quality:u8,cancelled:&AtomicBool)->Result<Vec<u8>>{
    validate(1,quality)?;check(cancelled)?;
    if !frame.role().is_color()||u64::from(frame.width())*u64::from(frame.height())>MAX_PIXELS {
        return Err(error("UNSUPPORTED_OUTPUT","fastReview","JPEG review is limited to native sampled color images of at most 2,097,152 pixels"));
    }
    let packed=crate::gpu_output::pack_rgba_with_tone(frame,OutputOptions{format:OutputFormat::Rgba8,byte_order:ByteOrder::LittleEndian,transfer:TransferEncoding::Srgb,alpha:AlphaMode::Straight,alpha_zero_rgb:AlphaZeroRgb::Zero},tone,cancelled)?;
    encode_packed(&packed,quality,cancelled)
}
fn encode_packed(packed:&PackedPixels,quality:u8,cancelled:&AtomicBool)->Result<Vec<u8>>{
    validate(1,quality)?;check(cancelled)?;
    let pixels=u64::from(packed.width)*u64::from(packed.height);
    if !packed.role.is_color()||packed.format!=OutputFormat::Rgba8||packed.width==0||packed.height==0
        ||pixels>MAX_PIXELS||packed.row_stride!=packed.width.checked_mul(4).unwrap_or(0)
        ||packed.bytes.len()as u64!=pixels*4 {
        return Err(error("INVALID_IMAGE","fastReview","Expected bounded, native RGBA8 color presentation"));
    }
    let mut rgb=Vec::with_capacity(pixels as usize*3);
    for chunk in packed.bytes.chunks(16*1024){
        check(cancelled)?;
        for px in chunk.chunks_exact(4){
            if px[3]!=255{return Err(error("UNSUPPORTED_OUTPUT","fastReview","JPEG cannot preserve transparent presentation pixels; request exact RGBA PNG instead"));}
            rgb.extend_from_slice(&px[..3]);
        }
    }
    let mut bytes=Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes,quality)
        .encode(&rgb,packed.width,packed.height,image::ExtendedColorType::Rgb8)
        .map_err(|e|error("IMAGE_ENCODE","fastReview",&e.to_string()))?;
    check(cancelled)?;
    if bytes.len()>MAX_BYTES{return Err(error("LIMIT_EXCEEDED","fastReview","JPEG exceeds 2 MiB; choose a lower quality or reduced explicit divisor"));}
    Ok(bytes)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn fast_jpeg_is_bounded_and_refuses_alpha(){
        let mut p=PackedPixels{width:32,height:16,row_stride:128,format:OutputFormat::Rgba8,byte_order:ByteOrder::LittleEndian,role:crate::render::ImageRole::Color,hdr:false,bytes:[200,60,40,255].repeat(512)};
        let cancel=AtomicBool::new(false);
        for quality in [70,80,90]{
            let jpeg=encode_packed(&p,quality,&cancel).unwrap();assert!(jpeg.starts_with(&[0xff,0xd8]));assert!(jpeg.len()<MAX_BYTES);
            let image=image::load_from_memory_with_format(&jpeg,image::ImageFormat::Jpeg).unwrap().to_rgb8();
            assert_eq!(image.dimensions(),(32,16));for px in image.pixels(){for i in 0..3{assert!(px[i].abs_diff([200,60,40][i])<=4);}}
        }
        assert!(validate(8,80).is_err());assert!(validate(1,95).is_err());
        p.bytes[3]=254;assert_eq!(encode_packed(&p,80,&cancel).unwrap_err().code,"UNSUPPORTED_OUTPUT");
        p.bytes[3]=255;p.row_stride=127;assert_eq!(encode_packed(&p,80,&cancel).unwrap_err().code,"INVALID_IMAGE");
        p.row_stride=128;cancel.store(true,Ordering::Release);assert_eq!(encode_packed(&p,80,&cancel).unwrap_err().code,"CANCELLED");
    }
}
