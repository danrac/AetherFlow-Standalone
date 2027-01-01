//! A direct still-image density field is numeric red data, not display color.
//! Image identity is the same bounded native decoder used by mesh textures.
use crate::{document::{Document,ProjectItem,Layer,Time},modifiers::Modifier,Result,error};
pub const FEATURE:&str="mograph-surface-density-map.v1";
fn fail(id:&str,msg:&str)->crate::Error{error("INVALID_SURFACE_DENSITY",id,msg)}
pub fn is_image(item:&ProjectItem)->bool{
    item.kind=="image"&&item.path.as_deref().is_some_and(|p|std::path::Path::new(p).extension().is_some_and(|e|e.eq_ignore_ascii_case("png")))
}
pub fn validate(doc:&Document,m:&Modifier)->Result<()>{
    if m.surface_density_workflow.is_some(){
        if m.surface_density_map.is_some()||m.kind!="surface"||!matches!(m.node,Some(crate::mograph::Node::Surface{..}))||m.surface_placement.as_ref().is_some_and(|p|p.mode==crate::mograph::SurfaceMode::Vertices)||!doc.required_features.iter().any(|f|f==crate::mograph_graph_density::FEATURE){return Err(fail(&m.id,"Live Density requires an Area/Face Centers Surface stage without a PNG density map."));}
    }
    if let Some(id)=&m.surface_density_map{
        if m.surface_placement.as_ref().is_some_and(|p|p.mode==crate::mograph::SurfaceMode::Vertices){return Err(fail(id,"Density maps require Area or Face Centers; vertex UV seams are ambiguous."));}
        if !matches!(m.node,Some(crate::mograph::Node::Surface{..}))||m.kind!="surface"||!doc.required_features.iter().any(|f|f==FEATURE)||!doc.assets.iter().any(|a|a.id==*id&&is_image(a)){
            return Err(fail(id,"Density requires a native Surface placement and a PNG still-image asset."));
        }
    }
    Ok(())
}
pub(crate) struct Sampler{
    raster:Option<std::sync::Arc<crate::gpu_media::DecodedRaster>>,
    graph:Option<std::sync::Arc<crate::render::Image>>,
    uvs:std::sync::Arc<crate::media::CornerUvs>,
}
impl Sampler{
    pub(crate) fn load(doc:&Document,layer:&Layer,time:Time,m:&Modifier)->Result<Option<Self>>{
        if let Some(reference)=&m.surface_density_workflow{let graph=crate::mograph_graph_density::image(doc,reference,time)?;return Ok(Some(Self{raster:None,graph:Some(graph),uvs:crate::mesh_texture::coordinates(doc,layer,time)?}));}
        let Some(id)=&m.surface_density_map else{return Ok(None)};
        let item=doc.assets.iter().find(|a|a.id==*id&&is_image(a)).ok_or_else(||fail(id,"Missing PNG density asset."))?;
        let path=std::path::Path::new(item.path.as_deref().unwrap());
        // The raw decoder's ordinary inode/mtime cache can collide for an
        // immediate same-size overwrite on a coarse-timestamp filesystem.
        // Capture actual bounded bytes, not a mutable file key, here.
        let (bytes,_)=crate::media::read_gpu_source_bytes_with_key(path,128*1024*1024,id)?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n"){return Err(fail(id,"Density source must be a static PNG."));}
        let mut i=8usize;let mut reached_data=false;
        for _ in 0..4096 {
            let chunk=bytes.get(i..i+8).ok_or_else(||fail(id,"Invalid density PNG header."))?;
            if &chunk[4..]==b"acTL"{return Err(fail(id,"Animated PNG is not a static density map."));}
            if &chunk[4..]==b"IDAT"{reached_data=true;break;}
            if &chunk[4..]==b"IEND"{break;}
            let n=u32::from_be_bytes(chunk[..4].try_into().unwrap()) as usize;
            i=i.checked_add(n).and_then(|i|i.checked_add(12)).filter(|i|*i<=bytes.len()).ok_or_else(||fail(id,"Invalid density PNG chunk."))?;
        }
        if !reached_data{return Err(fail(id,"Density PNG has no bounded static image data."));}
        let digest=crate::particle_bake::sha256(&bytes);
        type Cache=std::sync::Mutex<Vec<([u8;32],std::sync::Arc<crate::gpu_media::DecodedRaster>)>>;
        static CACHE:std::sync::OnceLock<Cache>=std::sync::OnceLock::new();
        let cache=CACHE.get_or_init(Default::default);
        let previous=cache.lock().unwrap().iter().find(|(k,_)|*k==digest).map(|(_,v)|v.clone());
        let r=if let Some(r)=previous{r}else{
            let mut reader=image::ImageReader::with_format(std::io::Cursor::new(bytes),image::ImageFormat::Png);
            let mut limits=image::Limits::default();limits.max_image_width=Some(8192);limits.max_image_height=Some(8192);limits.max_alloc=Some(128*1024*1024);reader.limits(limits);
            let image=reader.decode().map_err(|_|fail(id,"Cannot decode static density PNG."))?;
            let r=std::sync::Arc::new(crate::gpu_media::DecodedRaster::from_dynamic_image(&image,true)?);
            if r.bytes.len()<=64*1024*1024{
                let mut cache=cache.lock().unwrap();while cache.len()>=4||cache.iter().map(|(_,v)|v.bytes.len()).sum::<usize>()+r.bytes.len()>64*1024*1024{cache.remove(0);}
                cache.push((digest,r.clone()));
            }
            r
        };
        use crate::gpu_media::{AlphaMode,ChannelOrder};
        if r.channel_order!=ChannelOrder::Native||!matches!(r.sample_bits,8|16)||!matches!(r.alpha_mode,AlphaMode::Opaque|AlphaMode::Straight)||r.width==0||r.height==0||u64::from(r.width)*u64::from(r.height)>16_777_216{
            return Err(fail(id,"Use an 8- or 16-bit numeric PNG, at most 16 megapixels."));
        }
        Ok(Some(Self{raster:Some(r),graph:None,uvs:crate::mesh_texture::coordinates(doc,layer,time)?}))
    }
    fn pixel(&self,x:usize,y:usize)->f64{
        if let Some(g)=&self.graph{return g.pixels[y*g.width as usize+x][0].clamp(0.,1.) as f64;}
        let r=self.raster.as_ref().unwrap();let n=(r.sample_bits/8) as usize;
        let i=(y*r.width as usize+x)*r.channels as usize*n;
        if n==1{r.bytes[i] as f64/255.}else{u16::from_ne_bytes([r.bytes[i],r.bytes[i+1]]) as f64/65535.}
    }
    pub(crate) fn enabled(&self,m:&Modifier,sample_index:u32,triangle:Option<usize>,barycentric:Option<[f64;3]>)->Result<bool>{
        let tri=triangle.and_then(|i|self.uvs.get(i)).copied().flatten().ok_or_else(||fail(&m.id,"Placement has no unambiguous native triangle UV."))?;
        let w=barycentric.ok_or_else(||fail(&m.id,"Placement has no native barycentric UV witness."))?;
        let uv:[f64;2]=std::array::from_fn(|j|(0..3).map(|i|tri[i][j]*w[i]).sum());
        if uv.iter().any(|x|!x.is_finite()){return Err(fail(&m.id,"Invalid native density UV."));}
        let (width,height)=self.graph.as_ref().map(|g|(g.width,g.height)).unwrap_or_else(||{let r=self.raster.as_ref().unwrap();(r.width,r.height)});
        let x=uv[0].clamp(0.,1.)*width as f64-0.5;
        let y=(1.-uv[1].clamp(0.,1.))*height as f64-0.5;
        let ix=x.floor();let iy=y.floor();let fx=x-ix;let fy=y-iy;
        let at=|a:f64,b:f64|self.pixel(a.clamp(0.,(width-1)as f64) as usize,b.clamp(0.,(height-1)as f64) as usize);
        let taps=[at(ix,iy),at(ix+1.,iy),at(ix,iy+1.),at(ix+1.,iy+1.)];
        if taps.iter().all(|v|*v==1.){return Ok(true)}
        if taps.iter().all(|v|*v==0.){return Ok(false)}
        let value=(at(ix,iy)*(1.-fx)+at(ix+1.,iy)*fx)*(1.-fy)+(at(ix,iy+1.)*(1.-fx)+at(ix+1.,iy+1.)*fx)*fy;
        // Stable, independent random stream. Never re-stratify survivors.
        Ok(value>=1.||value>0.&&crate::modifiers::random(m.seed^0x7e5a9b31,sample_index)<value)
    }
}
