//! Exact editor-only half-open pixel domain; never mutates project dimensions.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct RegionRect { rect:[u32;4] }
impl RegionRect{
    pub fn new(width:u32,height:u32,rect:[u32;4])->crate::Result<Self>{
        let [x0,y0,x1,y1]=rect;
        if x0>=x1||y0>=y1||x1>width||y1>height{return Err(unsupported("Choose a nonempty rectangle inside the original composition"));}
        Ok(Self{rect})
    }
    pub fn pixels(self)->[u32;4]{self.rect}
    pub fn extent(self)->[u32;2]{[self.rect[2]-self.rect[0],self.rect[3]-self.rect[1]]}
    pub(crate) fn grow(self,w:u32,h:u32,margin:u32)->Self{
        let [x0,y0,x1,y1]=self.rect;
        Self{rect:[x0.saturating_sub(margin),y0.saturating_sub(margin),x1.saturating_add(margin).min(w),y1.saturating_add(margin).min(h)]}
    }
    pub(crate) fn check(self,w:u32,h:u32)->crate::Result<()>{Self::new(w,h,self.rect).map(|_|())}
}
pub(crate) fn unsupported(message:&str)->crate::Error{crate::error("REGION_UNSUPPORTED","region render",message)}
pub(crate) fn native_layer(doc:&crate::document::Document,l:&crate::document::Layer)->bool{
    if l.blend!="normal"||l.matte.is_some()||!l.masks.is_empty()||l.effects.iter().any(|e|e.enabled)||crate::roto::attached(doc,l){return false;}
    if crate::mograph3d::generator(l){return true;}
    l.scene_3d&&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id&&(matches!(a.kind.as_str(),"primitive"|"mesh"|"solid")||
        (l.extrusion.is_some()&&matches!(a.kind.as_str(),"text"|"vector"|"shape")))))
}

/// An independent 2D overlay has no dependency on backdrop except its native pixel blend.
pub(crate) fn tail_overlay(doc:&crate::document::Document,l:&crate::document::Layer)->bool{
    if l.scene_3d||l.camera.is_some()||l.light.is_some()||l.matte.is_some()||l.shape.is_some()||
        !l.masks.is_empty()||!l.modifiers.is_empty()||l.effects.iter().any(|e|e.enabled)||crate::roto::attached(doc,l) {
        return false;
    }
    match l.source.as_ref(){
        None=>l.kind=="solid",
        Some(id)=>doc.assets.iter().find(|a|&a.id==id).is_some_and(|a|
            matches!(a.kind.as_str(),"solid"|"image"|"text")&&a.path_geometry.is_none()&&a.primitive.is_none()&&a.shape.is_none()),
    }
}
/// The full-domain native text-only raster is independent of shared 3D scene
/// shading. Copy its original-coordinate rectangle without CPU readback.
pub(crate) fn text_crop(frame:&crate::gpu_frame::GpuFrame,region:RegionRect,cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
    let output=copy_overlay_rect(frame,region,"Region native 2D text-only rectangle",cancelled)?;
    crate::profile_capture::count("Region native 2D text full-domain source pixels",u64::from(frame.width())*u64::from(frame.height()));
    crate::profile_capture::count("Region native 2D text copied original pixels",u64::from(output.width())*u64::from(output.height()));
    Ok(output)
}
pub(crate) fn guide_crop(frame:&crate::gpu_frame::GpuFrame,region:RegionRect,cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
    let output=copy_overlay_rect(frame,region,"Region native editor Guide rectangle",cancelled)?;
    crate::profile_capture::count("Region native Guide full-domain source pixels",u64::from(frame.width())*u64::from(frame.height()));
    crate::profile_capture::count("Region native Guide copied original pixels",u64::from(output.width())*u64::from(output.height()));
    Ok(output)
}
fn copy_overlay_rect(frame:&crate::gpu_frame::GpuFrame,region:RegionRect,label:&str,cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
    region.check(frame.width(),frame.height())?;
    crate::render::check_cancelled(cancelled)?;
    let context=frame.context();let [w,h]=region.extent();let [x,y,_,_]=region.pixels();
    let extent=wgpu::Extent3d{width:w,height:h,depth_or_array_layers:1};
    let texture=std::sync::Arc::new(context.device.create_texture(&wgpu::TextureDescriptor{
        label:Some(label),size:extent,mip_level_count:1,sample_count:1,
        dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba32Float,
        usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::STORAGE_BINDING|wgpu::TextureUsages::COPY_SRC|wgpu::TextureUsages::COPY_DST,view_formats:&[]}));
    let output=crate::gpu_frame::GpuFrame::from_texture(context.clone(),texture.clone(),w,h,frame.time(),frame.role(),frame.depth(),frame.hdr())?;
    let mut encoder=context.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo{texture:frame.texture(),mip_level:0,origin:wgpu::Origin3d{x,y,z:0},aspect:wgpu::TextureAspect::All},
        wgpu::TexelCopyTextureInfo{texture:&texture,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},extent);
    crate::render::check_cancelled(cancelled)?;
    context.queue.submit([encoder.finish()]);
    Ok(output)
}

/// Crop a previously rendered parent rectangle into the next smaller native
/// stage. Local coordinates are validated before the GPU copy.
pub(crate) fn subregion(frame:&crate::gpu_frame::GpuFrame,parent:RegionRect,child:RegionRect,cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
    let [px,py,pr,pb]=parent.pixels();let [x,y,r,b]=child.pixels();
    if x<px||y<py||r>pr||b>pb||parent.extent()!=[frame.width(),frame.height()]{return Err(unsupported("Region backdrop dependency is outside its rendered parent"));}
    let local=RegionRect::new(frame.width(),frame.height(),[x-px,y-py,r-px,b-py])?;
    copy_overlay_rect(frame,local,"Region ordered backdrop crop",cancelled)
}
/// Full-domain binding for the existing screen-refraction shader. Only the
/// prior explicitly shaded dependency rectangle is copied. Zero outside it
/// is never sampled by a published ROI; see the native stage halo planner.
pub(crate) fn sparse_background(transparent:&crate::gpu_frame::GpuFrame,prior:&crate::gpu_frame::GpuFrame,region:RegionRect,cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
    region.check(transparent.width(),transparent.height())?;
    if region.extent()!=[prior.width(),prior.height()]||!std::sync::Arc::ptr_eq(&transparent.context(),&prior.context())||transparent.depth()!=prior.depth()||transparent.hdr()!=prior.hdr()||transparent.time()!=prior.time(){return Err(unsupported("Region backdrop metadata mismatch"));}
    crate::render::check_cancelled(cancelled)?;
    let context=transparent.context();let extent=wgpu::Extent3d{width:transparent.width(),height:transparent.height(),depth_or_array_layers:1};
    let texture=std::sync::Arc::new(context.device.create_texture(&wgpu::TextureDescriptor{
        label:Some("Region sparse original-coordinate scene backdrop"),size:extent,mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba32Float,
        usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::STORAGE_BINDING|wgpu::TextureUsages::COPY_SRC|wgpu::TextureUsages::COPY_DST,view_formats:&[]}));
    let output=crate::gpu_frame::GpuFrame::from_texture(context.clone(),texture.clone(),extent.width,extent.height,prior.time(),prior.role(),prior.depth(),prior.hdr())?;
    let mut encoder=context.device.create_command_encoder(&Default::default());
    fn binding(texture:&wgpu::Texture,origin:wgpu::Origin3d)->wgpu::TexelCopyTextureInfo<'_>{wgpu::TexelCopyTextureInfo{texture,mip_level:0,origin,aspect:wgpu::TextureAspect::All}}
    encoder.copy_texture_to_texture(binding(transparent.texture(),wgpu::Origin3d::ZERO),binding(&texture,wgpu::Origin3d::ZERO),extent);
    let [x,y,_,_]=region.pixels();
    encoder.copy_texture_to_texture(binding(prior.texture(),wgpu::Origin3d::ZERO),binding(&texture,wgpu::Origin3d{x,y,z:0}),wgpu::Extent3d{width:prior.width(),height:prior.height(),depth_or_array_layers:1});
    crate::render::check_cancelled(cancelled)?;
    context.queue.submit([encoder.finish()]);
    crate::profile_capture::count("Region exact prior backdrop copied pixels",u64::from(prior.width())*u64::from(prior.height()));
    Ok(output)
}
