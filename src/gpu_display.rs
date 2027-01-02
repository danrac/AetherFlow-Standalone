//! GPU final-pass conversion from a resident linear frame to an egui-native
//! sRGB texture exposed through an `Rgba8Unorm` egui view.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_frame::GpuFrame,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use wgpu::util::DeviceExt;

use crate::color_finishing::{ProofView,ToneMapping};

const DISPLAY_WGSL: &str = concat!(include_str!("color_finishing.wgsl"), r#"
struct Params {
    dims: vec4<u32>, // output width, height, mode, checker tile size
    source_dims: vec4<u32>,
    background: vec4<f32>,
    viewport: vec4<f32>, // source origin x/y, output pixels per source pixel, enabled
    checker: vec4<f32>, // composition origin x/y, output pixels per source pixel, enabled
    tone: vec4<f32>,
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read_write> validation: array<atomic<u32>>;
@group(0) @binding(3) var matte: texture_2d<f32>;

fn finite_scalar(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

fn checked_sample(sample: vec4<f32>) -> vec4<f32> {
    let valid = all(vec4<bool>(
        finite_scalar(sample.r),
        finite_scalar(sample.g),
        finite_scalar(sample.b),
        finite_scalar(sample.a),
    )) && sample.a >= 0.0 && sample.a <= 1.0;
    if !valid {
        atomicOr(&validation[0], 1u);
        return vec4<f32>(0.0);
    }
    return sample;
}

fn linear_to_srgb(value: vec3<f32>) -> vec3<f32> {
    let low = value * 12.92;
    let high = 1.055 * pow(value, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(high, low, value <= vec3<f32>(0.0031308));
}
fn srgb_to_linear(value: vec3<f32>) -> vec3<f32> {
    let low = value / 12.92;
    let high = pow((value + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, value <= vec3<f32>(0.04045));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let gid = vec2<u32>(position.xy);
    var src = vec4<f32>(0.0);
    var source_position = vec2<f32>(0.0);
    if params.viewport.w > 0.5 {
        source_position = params.viewport.xy + (vec2<f32>(gid) + vec2<f32>(0.5)) / params.viewport.z;
        if all(source_position >= vec2<f32>(0.0)) && all(source_position < vec2<f32>(params.source_dims.xy)) {
            let sample_position = source_position - vec2<f32>(0.5);
            let base = vec2<i32>(floor(sample_position));
            let blend = fract(sample_position);
            let maximum = vec2<i32>(params.source_dims.xy) - vec2<i32>(1);
            let p00 = checked_sample(textureLoad(source, clamp(base, vec2<i32>(0), maximum), 0));
            let p10 = checked_sample(textureLoad(source, clamp(base + vec2<i32>(1, 0), vec2<i32>(0), maximum), 0));
            let p01 = checked_sample(textureLoad(source, clamp(base + vec2<i32>(0, 1), vec2<i32>(0), maximum), 0));
            let p11 = checked_sample(textureLoad(source, clamp(base + vec2<i32>(1, 1), vec2<i32>(0), maximum), 0));
            src = mix(mix(p00, p10, blend.x), mix(p01, p11, blend.x), blend.y);
        }
    } else {
        if all(params.source_dims.xy == params.dims.xy) {
            // At native resolution the box footprint is exactly one texel.
            // Avoid integer division, loop setup, and a sample counter for
            // every output pixel while preserving the same source value.
            src = checked_sample(textureLoad(source, vec2<i32>(gid), 0));
        } else {
            // Integrate each output pixel's exact footprint in source-pixel
            // coordinates. Boundary texels contribute only their overlap area.
            let footprint_min = vec2<f32>(gid) * vec2<f32>(params.source_dims.xy) / vec2<f32>(params.dims.xy);
            let footprint_max = vec2<f32>(gid + vec2<u32>(1u)) * vec2<f32>(params.source_dims.xy) / vec2<f32>(params.dims.xy);
            let start = vec2<u32>(floor(footprint_min));
            let end = min(vec2<u32>(ceil(footprint_max)), params.source_dims.xy);
            var total_weight = 0.0;
            for (var y = start.y; y < end.y; y += 1u) {
                let y0 = max(footprint_min.y, f32(y));
                let y1 = min(footprint_max.y, f32(y + 1u));
                let overlap_y = max(0.0, y1 - y0);
                for (var x = start.x; x < end.x; x += 1u) {
                    let x0 = max(footprint_min.x, f32(x));
                    let x1 = min(footprint_max.x, f32(x + 1u));
                    let weight = max(0.0, x1 - x0) * overlap_y;
                    src += checked_sample(textureLoad(source, vec2<i32>(i32(x), i32(y)), 0)) * weight;
                    total_weight += weight;
                }
            }
            src /= max(total_weight, 1.0e-20);
        }
    }
    // Every source texel was checked before the box/bilinear interpolation.
    // Interpolation is a convex combination, so an alpha just outside the
    // valid range here can only be floating-point accumulation error. Keep
    // nonfinite results as errors, then clamp this derived value below.
    let valid = all(vec4<bool>(
        finite_scalar(src.r),
        finite_scalar(src.g),
        finite_scalar(src.b),
        finite_scalar(src.a),
    ));
    if !valid {
        atomicOr(&validation[0], 1u);
        src = vec4<f32>(0.0);
    }
    let alpha = clamp(src.a, 0.0, 1.0);
    // Display-only channel inspection. RGB solos use straight source values,
    // Alpha is the exact numerical coverage encoded into a visible gray.
    if params.dims.z == 16u {return vec4<f32>(vec3<f32>(alpha),1.0);}
    if params.dims.z >= 12u && params.dims.z <= 15u {
        if params.dims.z == 15u {return vec4<f32>(srgb_to_linear(vec3<f32>(alpha)),1.0);}
        let straight=select(vec3<f32>(0.0), src.rgb/max(alpha,1e-20),alpha>0.0);
        return vec4<f32>(vec3<f32>(clamp(straight[params.dims.z-12u],0.0,1.0)),1.0);
    }
    if params.dims.z >= 7u {
        if params.dims.z == 7u {
            let straight = select(vec3<f32>(0.0), src.rgb / max(alpha, 1e-20), alpha > 0.0);
            let gamma_premultiplied = linear_to_srgb(clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0))) * alpha;
            return vec4<f32>(srgb_to_linear(gamma_premultiplied), alpha);
        }
        let matte_width = max(params.source_dims.z, 1u);
        let matte_height = max(params.source_dims.w, 1u);
        let matte_x = min(gid.x * matte_width / params.dims.x, matte_width - 1u);
        let matte_y = min(gid.y * matte_height / params.dims.y, matte_height - 1u);
        let coverage = textureLoad(matte, vec2<i32>(i32(matte_x), i32(matte_y)), 0).r;
        if !finite_scalar(coverage) || coverage < 0.0 || coverage > 1.0 {
            atomicOr(&validation[0], 1u);
        }
        let mask = clamp(coverage, 0.0, 1.0);
        if params.dims.z == 8u || params.dims.z == 9u {
            let gray = select(0.0, mask, finite_scalar(coverage));
            return vec4<f32>(srgb_to_linear(vec3<f32>(gray)), 1.0);
        }
        let straight = select(vec3<f32>(0.0), src.rgb / max(alpha, 1e-20), alpha > 0.0);
        let source_gamma = linear_to_srgb(clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0)));
        if params.dims.z == 10u {
            let amount = mask * 0.35;
            let overlaid = vec3<f32>(
                source_gamma.r * (1.0 - amount),
                source_gamma.g * (1.0 - amount) + amount,
                source_gamma.b * (1.0 - amount),
            );
            return vec4<f32>(srgb_to_linear(clamp(overlaid, vec3<f32>(0.0), vec3<f32>(1.0)) * alpha), alpha);
        }
        if params.dims.z == 17u {
            let amount=mask*alpha;
            return vec4<f32>(srgb_to_linear(source_gamma*amount),amount);
        }
        let checker = vec2<u32>(gid);
        let bg = select(110.0 / 255.0, 70.0 / 255.0, ((checker.x / 12u + checker.y / 12u) % 2u) == 0u);
        let amount = mask * alpha;
        let composite = source_gamma * amount + vec3<f32>(bg) * (1.0 - amount);
        return vec4<f32>(srgb_to_linear(clamp(composite, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0);
    }
    if params.dims.z == 3u {
        let straight = select(vec3<f32>(0.0), src.rgb / max(alpha, 1e-20), alpha > 0.0);
        return vec4<f32>(clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0)) * alpha, alpha);
    }
    if params.dims.z == 2u {
        let straight = select(vec3<f32>(0.0), src.rgb / max(alpha, 1e-20), alpha > 0.0);
        // Match egui's unmultiplied ColorImage upload: texture RGB is
        // premultiplied in gamma space before the native texture is sampled.
        var adjusted = straight;
        let proof = u32(params.background.w);
        if params.tone.z>0.0 {
            adjusted=sdr_tone_rgb(adjusted,params.tone);
            if !all(vec3<bool>(finite_scalar(adjusted.r),finite_scalar(adjusted.g),finite_scalar(adjusted.b))){
                atomicOr(&validation[0],1u);return vec4<f32>(0.0);
            }
        }
        if params.tone.w>0.0 {adjusted=soft_proof_rgb_gamut(adjusted,proof);}
        else if proof!=0u {adjusted=soft_proof_rgb(adjusted,proof);}
        let gamma_premultiplied = linear_to_srgb(clamp(adjusted, vec3<f32>(0.0), vec3<f32>(1.0))) * alpha;
        return vec4<f32>(srgb_to_linear(gamma_premultiplied), alpha);
    }
    var bg = params.background.rgb;
    if params.dims.z == 0u || params.dims.z == 4u || params.dims.z == 6u {
        let tile = max(params.dims.w, 1u);
        var checker_position = vec2<f32>(gid);
        if params.dims.z == 4u {
            checker_position = source_position;
        } else if params.dims.z == 6u {
            checker_position = params.checker.xy + vec2<f32>(gid) / params.checker.z;
        }
        let checker = vec2<u32>(max(vec2<f32>(0.0), floor(checker_position)));
        if ((checker.x / tile + checker.y / tile) % 2u) == 0u {
            bg = vec3<f32>(0.12);
        } else {
            bg = vec3<f32>(0.18);
        }
    }
    let proof = u32(params.background.w);
    // For soft proof, transform the actual straight composition color before
    // compositing the UI checker. The sRGB attachment encodes exactly once.
    var shown = src.rgb;
    if proof != 0u || params.tone.z>0.0 {
        var straight = select(vec3<f32>(0.0), src.rgb / max(alpha,1e-20), alpha > 0.0);
        if params.tone.z>0.0 {
            straight=sdr_tone_rgb(straight,params.tone);
            if !all(vec3<bool>(finite_scalar(straight.r),finite_scalar(straight.g),finite_scalar(straight.b))){
                atomicOr(&validation[0],1u);return vec4<f32>(0.0);
            }
        }
        if params.tone.w>0.0 {straight=soft_proof_rgb_gamut(straight,proof);}
        else if proof!=0u {straight=soft_proof_rgb(straight,proof);}
        else if params.tone.z>0.0 {straight=clamp(straight,vec3<f32>(0.0),vec3<f32>(1.0));}
        shown=straight*alpha;
    }
    let linear = shown + bg * (1.0 - alpha);
    return vec4<f32>(clamp(linear, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#);

struct Pipeline {
    device_id: usize,
    format: wgpu::TextureFormat,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Pipeline>>> = OnceLock::new();

const STATIC_UI_RGBA8_WGSL: &str = r#"
struct Params { dims: vec4<u32> };
@group(0) @binding(0) var<storage, read> source: array<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var output: texture_storage_2d<rgba8unorm, write>;

fn byte_at(index: u32) -> u32 {
    return (source[index >> 2u] >> ((index & 3u) * 8u)) & 255u;
}
fn premultiply(channel: u32, alpha: u32) -> u32 {
    let product = channel * alpha + 128u;
    return (product + (product >> 8u)) >> 8u;
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let pixel = gid.y * params.dims.x + gid.x;
    let channels = params.dims.z;
    let base = pixel * channels;
    if channels == 1u {
        // Display-only soft amber tint. Never used as a matte sample.
        let a = (byte_at(base) * 104u + 127u) / 255u;
        textureStore(output, vec2<i32>(gid.xy), vec4<f32>(
            f32(a), f32(premultiply(170u, a)), f32(premultiply(24u, a)), f32(a)) / 255.0);
        return;
    }
    let r = byte_at(base);
    let g = byte_at(base + 1u);
    let b = byte_at(base + 2u);
    var a = 255u;
    if channels == 4u { a = byte_at(base + 3u); }
    textureStore(output, vec2<i32>(gid.xy), vec4<f32>(
        f32(premultiply(r, a)), f32(premultiply(g, a)),
        f32(premultiply(b, a)), f32(a)) / 255.0);
}
"#;

struct StaticUiRgba8Pipeline {
    context: Weak<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static STATIC_UI_RGBA8_PIPELINE: OnceLock<Mutex<Option<StaticUiRgba8Pipeline>>> = OnceLock::new();

/// An egui-compatible display texture retaining the underlying wgpu resources.
pub struct GpuDisplayTexture {
    texture: Arc<wgpu::Texture>,
    view: Arc<wgpu::TextureView>,
    _logical_texture: Arc<gpu_context::LogicalTextureLease>,
    width: u32,
    height: u32,
}

impl GpuDisplayTexture {
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    pub fn texture(&self) -> &Arc<wgpu::Texture> {
        &self.texture
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

// Wireframe is a second native UI draw, not a beauty/material shader mode.
// An opaque geometric depth winner writes premultiplied cyan edge coverage
// or transparent interior. No light, texture, reflection or scene color
// input exists in this shader. Screen barycentric distance is linear.
const WIRE_OVERLAY_WGSL:&str=r#"
struct VertexOut{
    @builtin(position) pos:vec4<f32>,
    @location(0) @interpolate(linear) distance:vec3<f32>,
};
@vertex fn vs_wire(@location(0) pos:vec3<f32>,@location(1) distance:vec3<f32>)->VertexOut{
    var o:VertexOut;o.pos=vec4<f32>(pos,1.0);o.distance=distance;return o;
}
@fragment fn fs_wire(v:VertexOut)->@location(0) vec4<f32>{
    let distance=min(v.distance.x,min(v.distance.y,v.distance.z));
    let coverage=(1.0-smoothstep(0.15,1.25,distance))*0.82;
    return vec4<f32>(vec3<f32>(0.25,0.83,0.94)*coverage,coverage);
}
"#;
type WirePipelineCache=Mutex<Option<(Weak<GpuContext>,wgpu::RenderPipeline)>>;
static WIRE_PIPELINE:OnceLock<WirePipelineCache>=OnceLock::new();
fn wire_vertices(faces:&[crate::scene3d::WireTriangle],authored:[u32;2],extent:[u32;2],cancelled:&dyn Fn()->bool)->Result<Vec<u8>>{
    let mut bytes=Vec::with_capacity(faces.len().saturating_mul(72));
    let [w,h]=extent.map(|v|v as f32);let sx=w/authored[0] as f32;let sy=h/authored[1] as f32;
    for (index,face) in faces.iter().enumerate(){
        if index%256==0&&cancelled(){return Err(error("RENDER_SUPERSEDED","wireframe","Geometry overlay cancelled"));}
        let p=face.points.map(|p|[p[0]*sx,p[1]*sy,p[2]]);
        let cross=(p[1][0]-p[0][0])*(p[2][1]-p[0][1])-(p[1][1]-p[0][1])*(p[2][0]-p[0][0]);
        if !cross.is_finite()||cross.abs()<1e-8{continue;}
        let altitude:[f32;3]=std::array::from_fn(|i|{
            let a=p[(i+1)%3];let b=p[(i+2)%3];
            cross.abs()/((a[0]-b[0]).hypot(a[1]-b[1])).max(1e-6)
        });
        if altitude.iter().any(|v|!v.is_finite())||p.iter().flatten().any(|v|!v.is_finite()){
            return Err(error("INVALID_TRANSFORM","wireframe","Nonfinite projected triangle"));
        }
        for i in 0..3{
            // Near plane clipping already used the exact native original-edge
            // mask. Non-wire occluders write transparent color plus depth.
            let position=[p[i][0]*2./w-1.,1.-p[i][1]*2./h,p[i][2].clamp(0.,1.)];
            let distance:[f32;3]=std::array::from_fn(|j|if face.mask&(1<<j)==0{4096.}else if i==j{altitude[j]}else{0.});
            for q in position.into_iter().chain(distance){bytes.extend_from_slice(&q.to_le_bytes());}
        }
    }
    Ok(bytes)
}
/// Explicit viewport-only geometry-depth inspection. No beauty frame is
/// produced or modified. The result is a transparent native UI texture,
/// independent of proof/tone/material alpha/fog and all final/export routes.
pub fn prepare_wireframe_overlay_cancelable(doc:&crate::document::Document,time:crate::document::Time,
    extent:[u32;2],cancelled:&dyn Fn()->bool)->Result<GpuDisplayTexture>{
    let [width,height]=extent;
    if width==0||height==0||width>4096||height>4096||u64::from(width)*u64::from(height)>4_194_304{
        return Err(error("LIMIT_EXCEEDED","wireframe","Independent overlay display exceeds four million pixels"));
    }
    let faces=crate::scene3d::capture_wireframe_geometry(doc,time,cancelled)?;
    let bytes=wire_vertices(&faces,[doc.composition().width,doc.composition().height],extent,cancelled)?;
    drop(faces);
    if cancelled(){return Err(error("RENDER_SUPERSEDED","wireframe","Geometry overlay cancelled"));}
    let context=gpu_context::shared().map_err(|e|error("GPU_UNAVAILABLE","wireframe",&e))?;
    let device=&context.device;
    if bytes.len() as u64>device.limits().max_buffer_size||width>device.limits().max_texture_dimension_2d||height>device.limits().max_texture_dimension_2d{
        return Err(error("GPU_RESOURCE_BUDGET","wireframe","Independent overlay exceeds native GPU resource limits"));
    }
    let mut reservation=context.reserve_transient(bytes.len().max(24) as u64+u64::from(width)*u64::from(height)*8,"viewport wireframe geometry/depth")?;
    let pipeline={
        let mut cache=WIRE_PIPELINE.get_or_init(||Mutex::new(None)).lock().map_err(|_|error("GPU_DISPLAY_ERROR","wireframe","Pipeline cache unavailable"))?;
        if cache.as_ref().is_none_or(|(owner,_)|owner.upgrade().is_none_or(|c|!Arc::ptr_eq(&c,&context))){
            let _guard=context.pipeline_lock.lock().map_err(|_|error("GPU_DISPLAY_ERROR","wireframe","Pipeline lock unavailable"))?;
            let scope=device.push_error_scope(wgpu::ErrorFilter::Validation);
            let shader=device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Independent geometry-depth wireframe"),source:wgpu::ShaderSource::Wgsl(WIRE_OVERLAY_WGSL.into())});
            let attributes=wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3];
            let pipeline=device.create_render_pipeline(&wgpu::RenderPipelineDescriptor{
                label:Some("Viewport-only geometric wireframe"),layout:None,
                vertex:wgpu::VertexState{module:&shader,entry_point:Some("vs_wire"),compilation_options:Default::default(),
                    buffers:&[Some(wgpu::VertexBufferLayout{array_stride:24,step_mode:wgpu::VertexStepMode::Vertex,attributes:&attributes})]},
                primitive:wgpu::PrimitiveState::default(),
                depth_stencil:Some(wgpu::DepthStencilState{format:wgpu::TextureFormat::Depth32Float,depth_write_enabled:Some(true),
                    depth_compare:Some(wgpu::CompareFunction::Greater),stencil:Default::default(),bias:Default::default()}),
                multisample:Default::default(),fragment:Some(wgpu::FragmentState{module:&shader,entry_point:Some("fs_wire"),
                    compilation_options:Default::default(),targets:&[Some(wgpu::ColorTargetState{format:wgpu::TextureFormat::Rgba8Unorm,blend:None,write_mask:wgpu::ColorWrites::ALL})]}),
                multiview_mask:None,cache:None,
            });
            if let Some(e)=pollster::block_on(scope.pop()){return Err(error("GPU_DISPLAY_ERROR","wireframe",&e.to_string()));}
            *cache=Some((Arc::downgrade(&context),pipeline));
        }
        cache.as_ref().unwrap().1.clone()
    };
    let size=wgpu::Extent3d{width,height,depth_or_array_layers:1};
    let texture=Arc::new(device.create_texture(&wgpu::TextureDescriptor{label:Some("Transparent wireframe UI overlay"),
        size,mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba8Unorm,
        usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::RENDER_ATTACHMENT|wgpu::TextureUsages::COPY_SRC,view_formats:&[]}));
    let logical_texture=Arc::new(context.track_logical_texture(&texture)?);
    let view=Arc::new(texture.create_view(&Default::default()));
    let depth=device.create_texture(&wgpu::TextureDescriptor{label:Some("Independent wireframe geometric depth"),
        size,mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Depth32Float,
        usage:wgpu::TextureUsages::RENDER_ATTACHMENT,view_formats:&[]});
    let depth_view=depth.create_view(&Default::default());
    let zero=[0u8;24];
    let vertices=device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Actual projected native wire vertices"),
        contents:if bytes.is_empty(){&zero}else{&bytes},usage:wgpu::BufferUsages::VERTEX});
    let mut encoder=device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("Independent translucent edge pass")});
    {
        let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor{label:Some("Wireframe geometry depth only"),
            color_attachments:&[Some(wgpu::RenderPassColorAttachment{view:&view,depth_slice:None,resolve_target:None,
                ops:wgpu::Operations{load:wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),store:wgpu::StoreOp::Store}})],
            depth_stencil_attachment:Some(wgpu::RenderPassDepthStencilAttachment{view:&depth_view,
                depth_ops:Some(wgpu::Operations{load:wgpu::LoadOp::Clear(0.),store:wgpu::StoreOp::Discard}),stencil_ops:None}),
            timestamp_writes:None,occlusion_query_set:None,multiview_mask:None});
        pass.set_pipeline(&pipeline);pass.set_vertex_buffer(0,vertices.slice(..));pass.draw(0..(bytes.len()/24) as u32,0..1);
    }
    if cancelled(){return Err(error("RENDER_SUPERSEDED","wireframe","Geometry overlay cancelled"));}
    let fence=context.submit_scene_fence(encoder.finish());reservation.track_submission(&fence.submission);
    context.wait_scene_fence(&fence,std::time::Duration::from_secs(10)).map_err(|e|error("GPU_DISPLAY_ERROR","wireframe",&e))?;
    context.ensure_healthy().map_err(|e|error("GPU_DEVICE_ERROR","wireframe",&e))?;
    if cancelled(){return Err(error("RENDER_SUPERSEDED","wireframe","Geometry overlay cancelled"));}
    Ok(GpuDisplayTexture{texture,view,_logical_texture:logical_texture,width,height})
}

/// Convert decoded, gamma-encoded RGB8/RGBA8 UI pixels to egui's exact
/// premultiplied byte representation on the GPU. No color transfer or
/// filtering is performed; this path is for static UI assets only.
pub fn prepare_static_ui_rgba8(
    source_bytes: &[u8],
    width: u32,
    height: u32,
    channels: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    if !matches!(channels, 3 | 4) {
        return Err(error("INVALID_VALUE", "gpu-display.static-ui", "expected RGB8 or RGBA8"));
    }
    prepare_ui_pixels(source_bytes, width, height, channels, true, cancelled)
}

/// Overlay for the exact current Roto Brush gesture only. The receiving
/// renderer uses the shared wgpu queue, so sampling follows this submission.
pub(crate) fn prepare_provisional_roto_overlay(
    selection8: &[u8], width: u32, height: u32, cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    if width > 512 || height > 512 {
        return Err(error("LIMIT_EXCEEDED", "gpu-display.roto-provisional", "preview exceeds bounds"));
    }
    prepare_ui_pixels(selection8, width, height, 1, false, cancelled)
}

fn prepare_ui_pixels(
    source_bytes: &[u8], width: u32, height: u32, channels: u32,
    wait_for_completion: bool, cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    const MAX_PIXELS: u64 = 2_000_000;
    if width == 0 || height == 0 || !matches!(channels, 1 | 3 | 4) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.static-ui",
            "decoded UI image must be nonempty RGB8 or RGBA8",
        ));
    }
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .filter(|pixels| *pixels <= MAX_PIXELS)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-display.static-ui",
                "pixel limit exceeded",
            )
        })?;
    if width > 4096 || height > 4096 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-display.static-ui",
            "decoded UI dimensions exceed the texture limit",
        ));
    }
    let expected = pixels
        .checked_mul(u64::from(channels))
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-display.static-ui",
                "byte count overflow",
            )
        })?;
    if source_bytes.len() != expected {
        return Err(error(
            "INVALID_IMAGE",
            "gpu-display.static-ui",
            "decoded UI byte length does not match its RGB8/RGBA8 layout",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-display.static-ui",
            "conversion cancelled",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-display.static-ui", &message))?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display.static-ui", &message))?;
    if width > context.device.limits().max_texture_dimension_2d
        || height > context.device.limits().max_texture_dimension_2d
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-display.static-ui",
            "decoded UI dimensions exceed this device's texture limit",
        ));
    }
    let padded_len = source_bytes
        .len()
        .checked_add(3)
        .map(|length| length & !3)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-display.static-ui",
                "buffer size overflow",
            )
        })?;
    let transient_bytes = u64::try_from(padded_len)
        .ok()
        .and_then(|bytes| bytes.checked_add(16))
        .and_then(|bytes| bytes.checked_add(pixels.checked_mul(4)?))
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-display.static-ui",
                "reservation overflow",
            )
        })?;
    let mut reservation = context.reserve_transient(transient_bytes, "static UI pixel upload")?;
    let mut padded = vec![0u8; padded_len];
    padded[..source_bytes.len()].copy_from_slice(source_bytes);
    let source_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("decoded static UI RGB8/RGBA8 pixels"),
            contents: &padded,
            usage: wgpu::BufferUsages::STORAGE,
        });
    drop(padded);
    let mut params = Vec::with_capacity(16);
    params.extend_from_slice(&width.to_le_bytes());
    params.extend_from_slice(&height.to_le_bytes());
    params.extend_from_slice(&channels.to_le_bytes());
    params.extend_from_slice(&0u32.to_le_bytes());
    let parameter_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("static UI pixel layout"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("egui premultiplied static UI texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }));
    // Account for the output as soon as it is allocated, even if a later
    // bind-group or submission step fails.
    let logical_texture = Arc::new(context.track_logical_texture(&texture)?);
    let view = Arc::new(texture.create_view(&Default::default()));
    let cache = STATIC_UI_RGBA8_PIPELINE.get_or_init(|| Mutex::new(None));
    let mut cache = cache.lock().map_err(|_| {
        error(
            "GPU_DISPLAY_ERROR",
            "gpu-display.static-ui",
            "pipeline cache is unavailable",
        )
    })?;
    let cache_matches = cache.as_ref().is_some_and(|cached| {
        cached
            .context
            .upgrade()
            .is_some_and(|owner| Arc::ptr_eq(&owner, &context))
    });
    if !cache_matches {
        let _pipeline_guard = context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_DISPLAY_ERROR",
                "gpu-display.static-ui",
                "device pipeline lock is unavailable",
            )
        })?;
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display.static-ui", &message))?;
        let validation_scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("static UI premultiply bindings"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(4),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(16),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            });
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("egui static UI integer premultiply"),
                source: wgpu::ShaderSource::Wgsl(STATIC_UI_RGBA8_WGSL.into()),
            });
        let pipeline_layout =
            context
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("static UI premultiply pipeline layout"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("static UI RGBA8 premultiply pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        if let Some(validation) = pollster::block_on(validation_scope.pop()) {
            return Err(error(
                "GPU_SHADER_INVALID",
                "gpu-display.static-ui",
                &validation.to_string(),
            ));
        }
        *cache = Some(StaticUiRgba8Pipeline {
            context: Arc::downgrade(&context),
            layout,
            pipeline,
        });
    }
    let cached = cache.as_ref().expect("static UI pipeline initializes");
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("static UI premultiply resources"),
            layout: &cached.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: parameter_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("static UI premultiply encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("static UI exact premultiply"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&cached.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    drop(cache);
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-display.static-ui",
            "conversion cancelled",
        ));
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    if !wait_for_completion {
        return Ok(GpuDisplayTexture { texture, view, _logical_texture: logical_texture, width, height });
    }
    let (done_sender, done_receiver) = std::sync::mpsc::sync_channel(1);
    context.queue.on_submitted_work_done(move || {
        let _ = done_sender.send(());
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-display.static-ui",
                "conversion cancelled while GPU work was in flight",
            ));
        }
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display.static-ui", &message))?;
        match done_receiver.try_recv() {
            Ok(()) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "GPU_DISPLAY_ERROR",
                    "gpu-display.static-ui",
                    "GPU completion notification disconnected",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(error(
                "GPU_DISPLAY_ERROR",
                "gpu-display.static-ui",
                "GPU conversion did not complete before the bounded deadline",
            ));
        }
        context
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|gpu_error| {
                error(
                    "GPU_DISPLAY_ERROR",
                    "gpu-display.static-ui",
                    &gpu_error.to_string(),
                )
            })?;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display.static-ui", &message))?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-display.static-ui",
            "conversion cancelled",
        ));
    }
    Ok(GpuDisplayTexture {
        texture,
        view,
        _logical_texture: logical_texture,
        width,
        height,
    })
}

/// Composite the linear premultiplied frame over the project background or
/// checker. The sRGB render attachment encodes for egui's native texture.
pub fn prepare(
    frame: &GpuFrame,
    project_background_linear: Option<[f32; 3]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_internal(
        frame,
        GpuDisplayPreparation {
            proof: ProofView::Legacy,
            tone:ToneMapping::default(),
            extent: [frame.width(), frame.height()],
            project_background_linear,
            preserve_alpha: false,
            viewport: None,
            checker: None,
            roto: None,
            channel:DisplayChannel::Rgb,
            cancelled,
        },
    )
}

/// Prepare a reduced-resolution, alpha-preserving display texture. The source
/// remains resident; box filtering, unpremultiplication and sRGB attachment
/// conversion happen in one GPU display pass.
pub fn prepare_canvas_sized(
    frame: &GpuFrame,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_internal(
        frame,
        GpuDisplayPreparation {
            proof: ProofView::Legacy,
            tone:ToneMapping::default(),
            extent: [width, height],
            project_background_linear: None,
            preserve_alpha: true,
            viewport: None,
            checker: None,
            roto: None,
            channel:DisplayChannel::Rgb,
            cancelled,
        },
    )
}

/// Studio presentation texture keeps alpha so the canvas paints a stable
/// screen-space transparency backdrop independent of render resolution.
pub fn prepare_viewer_sized_with_tone(
    frame:&GpuFrame,width:u32,height:u32,proof:ProofView,tone:ToneMapping,
    cancelled:&dyn Fn()->bool,
)->Result<GpuDisplayTexture>{
    prepare_internal(frame,GpuDisplayPreparation {
        proof,tone,extent:[width,height],project_background_linear:None,preserve_alpha:true,
        viewport:None,checker:None,roto:None,channel:DisplayChannel::Rgb,cancelled,
    })
}

/// Prepare a reduced-resolution Studio preview while retaining the opaque
/// project-background contract used by the main composition viewer. The
/// source is still rendered at full resolution; this pass performs the
/// preview downsample and display conversion on the GPU.
pub fn prepare_sized(
    frame: &GpuFrame,
    width: u32,
    height: u32,
    project_background_linear: Option<[f32; 3]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_sized_with_proof(frame,width,height,project_background_linear,ProofView::Legacy,cancelled)
}
pub fn prepare_sized_with_proof(
    frame: &GpuFrame,
    width: u32,
    height: u32,
    project_background_linear: Option<[f32; 3]>,
    proof: ProofView,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_sized_with_tone(frame,width,height,project_background_linear,proof,ToneMapping::default(),cancelled)
}
pub fn prepare_sized_with_tone(
    frame:&GpuFrame,width:u32,height:u32,project_background_linear:Option<[f32;3]>,
    proof:ProofView,tone:ToneMapping,cancelled:&dyn Fn()->bool
)->Result<GpuDisplayTexture>{
    prepare_internal(frame,GpuDisplayPreparation {
        proof,tone,extent:[width,height],project_background_linear,preserve_alpha:false,
        viewport:None,checker:None,roto:None,channel:DisplayChannel::Rgb,cancelled,
    })
}

/// Crop a resident frame into a viewport and composite it over the project
/// background or checker directly into an egui-compatible GPU texture. This
/// preserves viewport placement while avoiding an intermediate CPU image.
pub fn prepare_viewport(
    frame: &GpuFrame,
    origin: [f32; 2],
    pixels_per_source_pixel: f32,
    width: u32,
    height: u32,
    project_background_linear: Option<[f32; 3]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_internal(
        frame,
        GpuDisplayPreparation {
            proof: ProofView::Legacy,
            tone:ToneMapping::default(),
            extent: [width, height],
            project_background_linear,
            preserve_alpha: false,
            viewport: Some([origin[0], origin[1], pixels_per_source_pixel]),
            checker: None,
            roto: None,
            channel:DisplayChannel::Rgb,
            cancelled,
        },
    )
}

/// Composite a frame already rerasterized for a viewport, anchoring checker
/// squares to composition coordinates rather than the cropped output origin.
pub fn prepare_viewport_frame(
    frame: &GpuFrame,
    composition_origin: [f32; 2],
    pixels_per_source_pixel: f32,
    project_background_linear: Option<[f32; 3]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_viewport_frame_with_proof(frame,composition_origin,pixels_per_source_pixel,project_background_linear,ProofView::Legacy,cancelled)
}
pub fn prepare_viewport_frame_with_proof(
    frame: &GpuFrame,
    composition_origin: [f32; 2],
    pixels_per_source_pixel: f32,
    project_background_linear: Option<[f32; 3]>,
    proof: ProofView,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_viewport_frame_with_tone(frame,composition_origin,pixels_per_source_pixel,project_background_linear,proof,ToneMapping::default(),cancelled)
}
pub fn prepare_viewport_frame_with_tone(
    frame:&GpuFrame,composition_origin:[f32;2],pixels_per_source_pixel:f32,project_background_linear:Option<[f32;3]>,
    proof:ProofView,tone:ToneMapping,cancelled:&dyn Fn()->bool
)->Result<GpuDisplayTexture>{
    prepare_internal(frame,GpuDisplayPreparation {
        proof,tone,extent:[frame.width(),frame.height()],project_background_linear,preserve_alpha:false,
        viewport:None,checker:Some([composition_origin[0],composition_origin[1],pixels_per_source_pixel]),roto:None,channel:DisplayChannel::Rgb,cancelled,
    })
}

/// Render the Roto Brush source/selection/segmentation/alpha/composite views
/// directly into an egui-native display texture. Matte finishing remains owned
/// by the Roto matte loader; this stage replaces the per-pixel UI composition.
pub fn prepare_roto(
    frame: &GpuFrame,
    matte: Option<&crate::roto::Matte>,
    view: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    if view > 4 || (view != 0 && matte.is_none()) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.roto",
            "Roto view mode or matte input is invalid",
        ));
    }
    prepare_internal(
        frame,
        GpuDisplayPreparation {
            proof: ProofView::Legacy,
            tone:ToneMapping::default(),
            extent: [frame.width(), frame.height()],
            project_background_linear: None,
            preserve_alpha: false,
            viewport: None,
            checker: None,
            roto: Some((matte.map(RotoMatteSource::Cpu), view)),
            channel:DisplayChannel::Rgb,
            cancelled,
        },
    )
}

/// Present a finished Roto mask directly from its resident scalar texture.
/// The mask is retained through the display submission without a CPU pixel copy.
pub fn prepare_roto_resident(
    frame: &GpuFrame,
    matte: Option<&crate::gpu_roto_matte::GpuRotoMatte>,
    view: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_roto_resident_mode(frame,matte,view,false,cancelled)
}
/// Viewer composite keeps actual matte alpha; diagnostic modes remain unchanged.
pub fn prepare_roto_resident_viewer(
    frame: &GpuFrame,
    matte: Option<&crate::gpu_roto_matte::GpuRotoMatte>,
    view: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    prepare_roto_resident_mode(frame,matte,view,true,cancelled)
}
fn prepare_roto_resident_mode(
    frame: &GpuFrame,
    matte: Option<&crate::gpu_roto_matte::GpuRotoMatte>,
    view: u8,
    preserve_alpha: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuDisplayTexture> {
    if view > 4 || (view != 0 && matte.is_none()) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.roto",
            "Roto view mode or matte input is invalid",
        ));
    }
    if matte.is_some_and(|matte| !Arc::ptr_eq(&frame.context(), &matte.context())) {
        return Err(error(
            "GPU_CONTEXT_MISMATCH",
            "gpu-display.roto",
            "Roto matte belongs to a different GPU context",
        ));
    }
    prepare_internal(
        frame,
        GpuDisplayPreparation {
            proof: ProofView::Legacy,
            tone:ToneMapping::default(),
            extent: [frame.width(), frame.height()],
            project_background_linear: None,
            preserve_alpha,
            viewport: None,
            checker: None,
            roto: Some((matte.map(RotoMatteSource::Gpu), view)),
            channel:DisplayChannel::Rgb,
            cancelled,
        },
    )
}

enum RotoMatteSource<'a> {
    Cpu(&'a crate::roto::Matte),
    Gpu(&'a crate::gpu_roto_matte::GpuRotoMatte),
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum DisplayChannel { #[default] Rgb, Red, Green, Blue, Alpha }
impl DisplayChannel {pub fn label(self)->&'static str{match self{Self::Rgb=>"RGB",Self::Red=>"Red",Self::Green=>"Green",Self::Blue=>"Blue",Self::Alpha=>"Alpha"}}}
pub fn prepare_canvas_channel(frame:&GpuFrame,width:u32,height:u32,channel:DisplayChannel,cancelled:&dyn Fn()->bool)->Result<GpuDisplayTexture>{
    prepare_internal(frame,GpuDisplayPreparation{proof:ProofView::Legacy,tone:ToneMapping::default(),extent:[width,height],project_background_linear:None,preserve_alpha:true,viewport:None,checker:None,roto:None,channel,cancelled})
}
struct GpuDisplayPreparation<'a> {
    proof: ProofView,
    tone:ToneMapping,
    extent: [u32; 2],
    project_background_linear: Option<[f32; 3]>,
    preserve_alpha: bool,
    viewport: Option<[f32; 3]>,
    checker: Option<[f32; 3]>,
    roto: Option<(Option<RotoMatteSource<'a>>, u8)>,
    channel: DisplayChannel,
    cancelled: &'a dyn Fn() -> bool,
}

const MAX_DISPLAY_BOX_SAMPLES_PER_PIXEL: u64 = 8_192;

// A non-integral footprint can straddle one extra texel at each endpoint.
fn display_box_axis_tap_bound(source: u32, destination: u32) -> u64 {
    if source == 0 || destination == 0 {
        return u64::MAX;
    }
    let quotient = u64::from(source / destination);
    let remainder = source % destination;
    quotient + if remainder == 0 { 0 } else { 2 }
}

fn display_box_sample_work_within_limit(source: [u32; 2], destination: [u32; 2]) -> bool {
    let horizontal = display_box_axis_tap_bound(source[0], destination[0]);
    let vertical = display_box_axis_tap_bound(source[1], destination[1]);
    horizontal
        .checked_mul(vertical)
        .is_some_and(|samples| samples <= MAX_DISPLAY_BOX_SAMPLES_PER_PIXEL)
}

fn prepare_internal(
    frame: &GpuFrame,
    preparation: GpuDisplayPreparation<'_>,
) -> Result<GpuDisplayTexture> {
    let GpuDisplayPreparation {
        proof,tone,
        extent: [width, height],
        project_background_linear,
        preserve_alpha,
        viewport,
        checker,
        roto,
        channel,
        cancelled,
    } = preparation;
    if !tone.valid(){return Err(error("INVALID_TONE_MAPPING","gpu-display","Invalid SDR exposure"));}
    if !frame.role().is_color() && !preserve_alpha {
        return Err(error(
            "INVALID_IMAGE",
            "gpu-display",
            "only color frames can be displayed",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-display",
            "display conversion was cancelled",
        ));
    }
    let context = frame.context();
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display", &message))?;
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || (viewport.is_none() && (width > frame.width() || height > frame.height()))
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.size",
            "display dimensions must be positive and no larger than the resident frame",
        ));
    }
    if viewport.is_none()
        && (width != frame.width() || height != frame.height())
        && !display_box_sample_work_within_limit([frame.width(), frame.height()], [width, height])
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.size",
            "fractional box downsample exceeds the per-output-pixel sample-work limit",
        ));
    }
    let format = if frame.role().is_color() {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let pipeline_guard = pipeline(&context, format)?;
    let pipeline = pipeline_guard
        .as_ref()
        .expect("display pipeline initializes before returning");
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GPU preview display texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        // Render conversion uses the sRGB attachment; egui requires a linear
        // UNORM view and samples the already-encoded bytes without decoding.
        view_formats: if frame.role().is_color() {
            &[wgpu::TextureFormat::Rgba8Unorm]
        } else {
            &[]
        },
    }));
    let render_view = texture.create_view(&Default::default());
    let view = Arc::new(if frame.role().is_color() {
        texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        })
    } else {
        texture.create_view(&Default::default())
    });
    let background = project_background_linear.unwrap_or([0.0; 3]);
    if background.iter().any(|value| !value.is_finite()) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.background",
            "background components must be finite",
        ));
    }
    let mut bytes = Vec::with_capacity(96);
    let matte_source = roto.as_ref().and_then(|(matte, _)| matte.as_ref());
    let (matte_width, matte_height, matte_texture, mut mask_reservation) = match matte_source {
        Some(RotoMatteSource::Cpu(matte)) => {
            let pixels = u64::from(matte.width)
                .checked_mul(u64::from(matte.height))
                .filter(|pixels| *pixels == matte.alpha.len() as u64)
                .ok_or_else(|| {
                    error(
                        "INVALID_IMAGE",
                        "gpu-display.roto",
                        "matte dimensions are invalid",
                    )
                })?;
            let bytes = pixels.checked_mul(4).ok_or_else(|| {
                error(
                    "LIMIT_EXCEEDED",
                    "gpu-display.roto",
                    "matte byte count overflow",
                )
            })?;
            let reservation = context.reserve_transient(bytes, "Roto reference matte upload")?;
            let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("CPU-reference Roto preview matte texture"),
                size: wgpu::Extent3d {
                    width: matte.width,
                    height: matte.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
            let mut bytes = Vec::with_capacity(matte.alpha.len() * 4);
            for value in &matte.alpha {
                if !value.is_finite() || !(0.0..=1.0).contains(value) {
                    return Err(error(
                        "INVALID_IMAGE",
                        "gpu-display.roto",
                        "matte contains invalid coverage",
                    ));
                }
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            context.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(matte.width * 4),
                    rows_per_image: Some(matte.height),
                },
                wgpu::Extent3d {
                    width: matte.width,
                    height: matte.height,
                    depth_or_array_layers: 1,
                },
            );
            (matte.width, matte.height, texture, Some(reservation))
        }
        Some(RotoMatteSource::Gpu(matte)) => (matte.width(), matte.height(), matte.texture(), None),
        None => {
            let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("GPU display dummy matte"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
            context.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &0.0f32.to_le_bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            (1, 1, texture, None)
        }
    };
    let matte_view = matte_texture.create_view(&Default::default());
    let normal_mode = if viewport.is_some() {
        if project_background_linear.is_some() {
            5
        } else {
            4
        }
    } else if checker.is_some() && project_background_linear.is_none() {
        6
    } else if preserve_alpha {
        if frame.role().is_color() {
            2
        } else {
            3
        }
    } else {
        u32::from(project_background_linear.is_some())
    };
    let mode = roto.as_ref().map_or(normal_mode, |(_, view)| match view {
        0 => 7,
        1 => 10,
        2 => 8,
        3 => 9,
        _ if preserve_alpha => 17,
        _ => 11,
    });
    let mode=match channel{DisplayChannel::Rgb=>mode,DisplayChannel::Red=>12,DisplayChannel::Green=>13,DisplayChannel::Blue=>14,DisplayChannel::Alpha=>if frame.role().is_color(){15}else{16}};
    for value in [
        width,
        height,
        mode,
        16,
        frame.width(),
        frame.height(),
        matte_width,
        matte_height,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [background[0], background[1], background[2], proof.code() as f32] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let viewport = viewport.unwrap_or([0.0, 0.0, 1.0]);
    if viewport.iter().any(|value| !value.is_finite())
        || (mode == 4 || mode == 5) && viewport[2] <= 0.0
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.viewport",
            "viewport origin and scale must be finite and scale must be positive",
        ));
    }
    for value in [
        viewport[0],
        viewport[1],
        viewport[2],
        if mode == 4 || mode == 5 { 1.0 } else { 0.0 },
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let checker = checker.unwrap_or([0.0, 0.0, 1.0]);
    if checker.iter().any(|value| !value.is_finite()) || (mode == 6 && checker[2] <= 0.0) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-display.checker",
            "checker origin and scale must be finite and scale must be positive",
        ));
    }
    for value in [
        checker[0],
        checker[1],
        checker[2],
        if mode == 6 { 1.0 } else { 0.0 },
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for v in tone.uniform(){bytes.extend_from_slice(&v.to_le_bytes());}
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU preview display parameters"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let validation = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU display validation status"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let validation_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU display validation readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let source_view = frame.texture().create_view(&Default::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU preview display pass"),
            layout: &pipeline.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: validation.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&matte_view),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU preview display conversion"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("display/convert");
    let timestamp_writes = timestamp_token
        .as_ref()
        .map(|token| token.render_descriptor());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("GPU preview display conversion"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &render_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_buffer_to_buffer(&validation, 0, &validation_readback, 0, 4);
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-display",
            "display conversion was cancelled",
        ));
    }
    let submission = context.queue.submit([encoder.finish()]);
    if let Some(reservation) = &mut mask_reservation {
        // The display pass is waited below; use the submission index to keep
        // the process-wide transient permit valid if an early error occurs.
        reservation.track_submission(&submission);
    }
    if let Some(Some(RotoMatteSource::Gpu(matte))) = roto.as_ref().map(|(matte, _)| matte.as_ref())
    {
        matte.track_transient_submission(&submission);
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    validation_readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|e| error("GPU_DISPLAY_ERROR", "gpu-display", &e.to_string()))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| error("GPU_DISPLAY_ERROR", "gpu-display", &e.to_string()))?
        .map_err(|e| error("GPU_DISPLAY_ERROR", "gpu-display", &e.to_string()))?;
    let status = validation_readback
        .slice(..)
        .get_mapped_range()
        .map_err(|e| error("GPU_DISPLAY_ERROR", "gpu-display", &e.to_string()))?;
    let invalid_pixels = u32::from_le_bytes(status[..4].try_into().unwrap());
    drop(status);
    validation_readback.unmap();
    if invalid_pixels != 0 {
        return Err(error(
            "INVALID_IMAGE",
            "gpu-display",
            "resident frame contains nonfinite color or alpha outside [0, 1]",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-display", &message))?;
    let logical_texture = Arc::new(context.track_logical_texture(&texture)?);
    Ok(GpuDisplayTexture {
        texture,
        view,
        _logical_texture: logical_texture,
        width,
        height,
    })
}

fn pipeline(
    context: &Arc<GpuContext>,
    format: wgpu::TextureFormat,
) -> Result<std::sync::MutexGuard<'static, Option<Pipeline>>> {
    let id = Arc::as_ptr(&context.device) as usize;
    let cache = PIPELINE.get_or_init(|| Mutex::new(None));
    let mut cache = cache.lock().map_err(|_| {
        error(
            "GPU_DISPLAY_ERROR",
            "gpu-display",
            "display pipeline cache is unavailable",
        )
    })?;
    if cache
        .as_ref()
        .is_none_or(|pipeline| pipeline.device_id != id || pipeline.format != format)
    {
        let layout = context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("GPU preview display bindings"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: std::num::NonZeroU64::new(96),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(4),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("GPU preview display shader"),
                source: wgpu::ShaderSource::Wgsl(DISPLAY_WGSL.into()),
            });
        let pipeline_layout =
            context
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("GPU preview display pipeline layout"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
        let render = context
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("GPU preview display pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        *cache = Some(Pipeline {
            device_id: id,
            format,
            bind_group_layout: layout,
            pipeline: render,
        });
    }
    Ok(cache)
}

#[cfg(test)]
mod tests {
    use super::DISPLAY_WGSL;
    use std::sync::Arc;

    #[test]
    fn fractional_box_work_bound_covers_nonintegral_footprints_and_refuses_unbounded_reduction() {
        assert_eq!(super::display_box_axis_tap_bound(640, 427), 3);
        assert_eq!(super::display_box_axis_tap_bound(640, 317), 4);
        assert!(super::display_box_sample_work_within_limit(
            [640, 317],
            [427, 211]
        ));
        assert!(super::display_box_sample_work_within_limit(
            [640, 317],
            [317, 157]
        ));
        assert!(!super::display_box_sample_work_within_limit(
            [4096, 4096],
            [1, 1]
        ));
        assert!(!super::display_box_sample_work_within_limit(
            [640, 317],
            [0, 1]
        ));
    }
    #[test]
    #[ignore="native GPU; actual independent wireframe depth/beauty parity/performance, no live project"]
    fn actual_native_independent_wireframe_overlay_moves_and_leaves_layout_beauty_exact(){
        use crate::{editor,primitives,render,scene_render_settings,session::{Session,Command},document::Time};
        use std::time::Instant;
        let mut empty=editor::blank();empty.composition_mut().width=320;empty.composition_mut().height=180;
        let (doc,id)=primitives::add(&empty,"cube").unwrap();
        let t=Time::new(0,1).unwrap();let context=crate::gpu_context::shared().unwrap();
        for layout in [false,true]{
            let mut work=doc.clone();if layout{scene_render_settings::request_layout_viewport(&mut work);}
            let start=Instant::now();let beauty=render::at_time_gpu_preview_cancelable(&work,t,1,&||false).unwrap();
            let beauty_ms=start.elapsed().as_secs_f64()*1000.;let pixels=beauty.readback_image().unwrap().pixels;
            let start=Instant::now();let overlay=super::prepare_wireframe_overlay_cancelable(&work,t,[320,180],&||false).unwrap();
            let overlay_ms=start.elapsed().as_secs_f64()*1000.;let edges=read_display_rgba8(&context,&overlay);
            assert!(edges.chunks_exact(4).any(|p|p[3]>0));assert!(edges.chunks_exact(4).any(|p|p[3]==0));
            assert_eq!(beauty.readback_image().unwrap().pixels,pixels,"overlay must not mutate the existing beauty");
            assert_eq!(render::at_time_gpu_preview_cancelable(&work,t,1,&||false).unwrap().readback_image().unwrap().pixels,pixels);
            let mut session=Session::new(work.clone()).unwrap();let mut moved=work.clone();
            moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=30.;
            session.apply(session.revision(),&[Command::ReplaceDocument{document:moved}]).unwrap();
            let new=super::prepare_wireframe_overlay_cancelable(session.document(),t,[320,180],&||false).unwrap();
            assert_ne!(read_display_rgba8(&context,&new),edges,"actual moved geometry must change overlay");
            session.undo(session.revision()).unwrap();
            let undo=super::prepare_wireframe_overlay_cancelable(session.document(),t,[320,180],&||false).unwrap();
            assert_eq!(read_display_rgba8(&context,&undo),edges,"undo exactly restores native overlay");
            eprintln!("wireframe layout={layout} beauty_ms={beauty_ms:.2} overlay_ms={overlay_ms:.2}");
        }
    }

    fn read_display_rgba8(
        context: &crate::gpu_context::GpuContext,
        display: &super::GpuDisplayTexture,
    ) -> Vec<u8> {
        let row = display.width() * 4;
        let stride =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractional box display readback"),
            size: u64::from(stride) * u64::from(display.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(display.height()),
                },
            },
            wgpu::Extent3d {
                width: display.width(),
                height: display.height(),
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .expect("display readback completes");
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("readback callback arrives")
            .expect("readback maps");
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .expect("mapped display readback");
        let mut out = Vec::with_capacity((row * display.height()) as usize);
        for y in 0..display.height() as usize {
            let start = y * stride as usize;
            out.extend_from_slice(&mapped[start..start + row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        out
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn provisional_roto_overlay_uses_exact_seed_samples_and_refuses_invalid_inputs() {
        let context = crate::gpu_context::shared().unwrap();
        let output = super::prepare_provisional_roto_overlay(&[0, 128, 255], 3, 1, &|| false)
            .expect("submit standalone native preview");
        // Independent expected premultiplied amber tint and transparent outside;
        // an odd extent also checks packed upload bounds.
        assert_eq!(read_display_rgba8(&context, &output),
            vec![0, 0, 0, 0, 52, 35, 5, 52, 104, 69, 10, 104]);
        assert!(super::prepare_provisional_roto_overlay(&[0], 513, 1, &|| false).is_err());
        assert!(super::prepare_provisional_roto_overlay(&[0], 2, 1, &|| false).is_err());
        assert!(super::prepare_provisional_roto_overlay(&[0], 1, 1, &|| true).is_err());
    }

    // Independent CPU reference. area=true integrates exact source-cell overlap;
    // false reproduces the prior equal-weight integer-block partition for contrast.
    fn display_reference_rgba8(
        source: &[[f32; 4]],
        sw: u32,
        sh: u32,
        dw: u32,
        dh: u32,
        area: bool,
    ) -> Vec<u8> {
        let encode = |v: f64| {
            let v = v.clamp(0.0, 1.0);
            let s = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
        };
        let mut out = Vec::with_capacity((dw * dh * 4) as usize);
        for y in 0..dh {
            let (y0, y1) = if area {
                (
                    f64::from(y) * f64::from(sh) / f64::from(dh),
                    f64::from(y + 1) * f64::from(sh) / f64::from(dh),
                )
            } else {
                let a = y * sh / dh;
                let b = ((y + 1) * sh / dh).max(a + 1);
                (f64::from(a), f64::from(b))
            };
            for x in 0..dw {
                let (x0, x1) = if area {
                    (
                        f64::from(x) * f64::from(sw) / f64::from(dw),
                        f64::from(x + 1) * f64::from(sw) / f64::from(dw),
                    )
                } else {
                    let a = x * sw / dw;
                    let b = ((x + 1) * sw / dw).max(a + 1);
                    (f64::from(a), f64::from(b))
                };
                let (sx0, sx1, sy0, sy1) = if area {
                    (
                        x0.floor() as u32,
                        (x1.ceil() as u32).min(sw),
                        y0.floor() as u32,
                        (y1.ceil() as u32).min(sh),
                    )
                } else {
                    (x0 as u32, x1 as u32, y0 as u32, y1 as u32)
                };
                let mut sum = [0.0f64; 4];
                let mut weight_sum = 0.0;
                for sy in sy0..sy1 {
                    let wy = if area {
                        (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0)
                    } else {
                        1.0
                    };
                    for sx in sx0..sx1 {
                        let wx = if area {
                            (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0)
                        } else {
                            1.0
                        };
                        let w = wx * wy;
                        let p = source[(sy * sw + sx) as usize];
                        for c in 0..4 {
                            sum[c] += f64::from(p[c]) * w;
                        }
                        weight_sum += w;
                    }
                }
                for v in &mut sum {
                    *v /= weight_sum;
                }
                let bg = if (x / 16 + y / 16) % 2 == 0 {
                    0.12
                } else {
                    0.18
                };
                let a = sum[3].clamp(0.0, 1.0);
                out.extend_from_slice(&[
                    encode(sum[0] + bg * (1.0 - a)),
                    encode(sum[1] + bg * (1.0 - a)),
                    encode(sum[2] + bg * (1.0 - a)),
                    255,
                ]);
            }
        }
        out
    }

    fn output_delta(actual: &[u8], expected: &[u8]) -> (usize, u8) {
        assert_eq!(actual.len(), expected.len());
        let mut count = 0;
        let mut maximum = 0;
        for (&a, &b) in actual.iter().zip(expected) {
            let d = a.abs_diff(b);
            count += usize::from(d != 0);
            maximum = maximum.max(d);
        }
        (count, maximum)
    }

    #[test]
    #[ignore = "requires native Metal or DX12 GPU; bounded full-output readbacks"]
    fn fractional_area_preview_matches_independent_rgba_reference_and_distinguishes_old_partition()
    {
        use crate::{document::Time, gpu_frame::GpuFrame};
        const SW: u32 = 640;
        const SH: u32 = 360;
        let mut pixels = Vec::with_capacity((SW * SH) as usize);
        for y in 0..SH {
            for x in 0..SW {
                let a = ((x * 13 + y * 7) % 11) as f32 / 10.0;
                pixels.push([
                    (((x * 3 + y) % 17) as f32 / 16.0) * a,
                    (((x + y * 5) % 19) as f32 / 18.0) * a,
                    (((x * 7 + y * 2) % 23) as f32 / 22.0) * a,
                    a,
                ]);
            }
        }
        pixels[(111 * SW + 213) as usize] = [0.25, 0.125, 0.0625, 0.5];
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: SW,
            height: SH,
            time: Time::new(0, 1).unwrap(),
            pixels: pixels.clone(),
        };
        let frame = GpuFrame::upload_image(&image, 16, false).unwrap();
        let context = frame.context();
        for (dw, dh, fractional) in [
            (640, 360, false),
            (320, 180, false),
            (427, 240, true),
            (317, 179, true),
        ] {
            let display = super::prepare_sized(&frame, dw, dh, None, &|| false).unwrap();
            let actual = read_display_rgba8(&context, &display);
            let expected = display_reference_rgba8(&pixels, SW, SH, dw, dh, true);
            let (new_count, new_max) = output_delta(&actual, &expected);
            assert!(
                new_max <= 1,
                "fractional reference mismatch at {dw}x{dh}: {new_count} channels, max {new_max}"
            );
            if fractional {
                let old = display_reference_rgba8(&pixels, SW, SH, dw, dh, false);
                let (old_count, old_max) = output_delta(&old, &expected);
                assert!(
                    old_count > 0 && old_max > 0,
                    "fixture must distinguish old partition at {dw}x{dh}"
                );
                eprintln!("{dw}x{dh}: old-partition-vs-area {old_count} channels/max {old_max}; GPU-vs-area {new_count}/max {new_max}");
            } else {
                assert_eq!(
                    display_reference_rgba8(&pixels, SW, SH, dw, dh, false),
                    expected,
                    "native/integral control should preserve old equal-weight result"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native Metal or DX12 GPU; verifies refusal before output allocation"]
    fn fractional_area_work_limit_refuses_without_gpu_output_allocation() {
        use crate::{document::Time, gpu_frame::GpuFrame};
        let context = crate::gpu_context::shared().unwrap();
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 100,
            height: 100,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.125, 0.0625, 0.03125, 0.5]; 10_000],
        };
        let frame = GpuFrame::upload_image(&image, 16, false).unwrap();
        let before = context.logical_texture_usage().unwrap();
        let err = match super::prepare_sized(&frame, 1, 1, None, &|| false) {
            Ok(_) => panic!("100x100 to 1x1 must exceed the tap limit"),
            Err(err) => err,
        };
        assert_eq!(err.code, "INVALID_VALUE");
        let after = context.logical_texture_usage().unwrap();
        assert_eq!(
            (after.current_bytes, after.tracked_texture_count),
            (before.current_bytes, before.tracked_texture_count)
        );
        assert_eq!(image.pixels.len(), 10_000);
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn logical_texture_usage_tracks_aliases_cache_owners_and_cancellation() {
        use crate::{document::Time, gpu_context::GpuResourceUsage, gpu_frame::GpuFrame};

        let context = crate::gpu_context::shared().unwrap();
        let baseline: GpuResourceUsage = context.reset_gpu_resource_high_water().unwrap();
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 2,
            height: 2,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.2, 0.1, 0.05, 1.0]; 4],
        };
        let frame = GpuFrame::upload_image(&image, 32, false).unwrap();
        let after_frame = context.logical_texture_usage().unwrap();
        assert_eq!(
            after_frame.current_bytes,
            baseline.tracked_textures.current_bytes + 64
        );
        assert_eq!(
            after_frame.tracked_texture_count,
            baseline.tracked_textures.tracked_texture_count + 1
        );

        let retimed = frame.with_time(Time::new(1, 1).unwrap()).unwrap();
        let alias = GpuFrame::from_texture(
            context.clone(),
            frame.texture_arc(),
            2,
            2,
            Time::new(2, 1).unwrap(),
            crate::render::ImageRole::Color,
            32,
            false,
        )
        .unwrap();
        let cloned_handle = GpuFrame::from_texture(
            context.clone(),
            Arc::new(frame.texture().clone()),
            2,
            2,
            Time::new(3, 1).unwrap(),
            crate::render::ImageRole::Color,
            32,
            false,
        )
        .unwrap();
        let after_aliases = context.logical_texture_usage().unwrap();
        assert_eq!(after_aliases.current_bytes, after_frame.current_bytes);
        assert_eq!(
            after_aliases.tracked_texture_count,
            after_frame.tracked_texture_count
        );

        let cancelled = super::prepare(&frame, None, &|| true)
            .err()
            .expect("pre-cancelled display must fail before allocation");
        assert_eq!(cancelled.code, "RENDER_SUPERSEDED");
        let after_cancel = context.logical_texture_usage().unwrap();
        assert_eq!(after_cancel.current_bytes, after_aliases.current_bytes);
        assert_eq!(
            after_cancel.tracked_texture_count,
            after_aliases.tracked_texture_count
        );

        let display = Arc::new(super::prepare(&frame, None, &|| false).unwrap());
        let display_bytes = u64::from(display.width()) * u64::from(display.height()) * 4;
        let mut cache =
            std::collections::HashMap::from([(String::from("preview"), display.clone())]);
        let native_owner = display.clone();
        let after_display = context.logical_texture_usage().unwrap();
        assert_eq!(
            after_display.current_bytes,
            after_aliases.current_bytes + display_bytes
        );
        assert_eq!(
            after_display.tracked_texture_count,
            after_aliases.tracked_texture_count + 1
        );

        drop(cache.remove("preview"));
        drop(display);
        assert_eq!(
            context.logical_texture_usage().unwrap().current_bytes,
            after_display.current_bytes
        );
        drop(native_owner);
        let after_native_release = context.logical_texture_usage().unwrap();
        assert_eq!(
            after_native_release.current_bytes,
            after_aliases.current_bytes
        );
        assert_eq!(
            after_native_release.tracked_texture_count,
            after_aliases.tracked_texture_count
        );

        drop(frame);
        drop(retimed);
        drop(alias);
        let while_alias_remains = context.logical_texture_usage().unwrap();
        assert_eq!(
            while_alias_remains.current_bytes,
            after_aliases.current_bytes
        );
        drop(cloned_handle);
        let final_usage = context.logical_texture_usage().unwrap();
        assert_eq!(
            final_usage.current_bytes,
            baseline.tracked_textures.current_bytes
        );
        assert_eq!(
            final_usage.tracked_texture_count,
            baseline.tracked_textures.tracked_texture_count
        );
    }

    #[test]
    fn display_shader_has_fullscreen_vertex_and_srgb_fragment_contract() {
        let module = wgpu::naga::front::wgsl::parse_str(DISPLAY_WGSL)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(DISPLAY_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("display WGSL should validate");
        assert!(module.entry_points.iter().any(|entry| {
            entry.name == "vs_main" && entry.stage == wgpu::naga::ShaderStage::Vertex
        }));
        assert!(module.entry_points.iter().any(|entry| {
            entry.name == "fs_main" && entry.stage == wgpu::naga::ShaderStage::Fragment
        }));
    }

    #[test]
    #[ignore = "native GPU alpha display fixture; run only with exclusive GPU lease"]
    fn viewer_display_alpha_exact_native_full_half_and_soft_proof(){
        let image=crate::render::Image{role:crate::render::ImageRole::Color,width:2,height:2,
            time:crate::document::Time::new(0,1).unwrap(),pixels:vec![[0.2,0.1,0.05,0.5],[0.0,0.0,0.0,0.0],[0.5,0.4,0.3,1.0],[0.2,0.1,0.05,0.5]]};
        let frame=crate::gpu_frame::GpuFrame::upload_image(&image,32,true).unwrap();
        for (w,h) in [(2,2),(1,1)]{
            let old=super::prepare_canvas_sized(&frame,w,h,&||false).unwrap();
            let new=super::prepare_viewer_sized_with_tone(&frame,w,h,ProofView::Legacy,ToneMapping::default(),&||false).unwrap();
            let a=read_display_rgba8(&frame.context(),&old);
            let b=read_display_rgba8(&frame.context(),&new);
            assert_eq!(a,b,"default alpha texture matches existing canvas contract");
            let proof=super::prepare_viewer_sized_with_tone(&frame,w,h,ProofView::DisplayP3,ToneMapping::default(),&||false).unwrap();
            let c=read_display_rgba8(&frame.context(),&proof);
            assert_eq!(b.iter().skip(3).step_by(4).collect::<Vec<_>>(),c.iter().skip(3).step_by(4).collect::<Vec<_>>());
        }
        assert_eq!(frame.readback_image().unwrap().pixels,image.pixels);
    }

    #[test]
    #[ignore = "native GPU Roto viewer alpha; run only with exclusive GPU lease"]
    fn roto_viewer_composite_preserves_source_times_matte_alpha(){
        let image=crate::render::Image{role:crate::render::ImageRole::Color,width:1,height:1,time:crate::document::Time::new(0,1).unwrap(),pixels:vec![[0.2,0.1,0.05,0.5]]};
        let frame=crate::gpu_frame::GpuFrame::upload_image(&image,32,true).unwrap();
        let matte=crate::gpu_roto_matte::finish_luma16(1,1,&32768u16.to_le_bytes(),&crate::roto::Finish::default(),&||false).unwrap();
        let legacy=super::prepare_roto_resident(&frame,Some(&matte),4,&||false).unwrap();
        let viewer=super::prepare_roto_resident_viewer(&frame,Some(&matte),4,&||false).unwrap();
        assert_eq!(read_display_rgba8(&frame.context(),&legacy)[3],255);
        assert!(read_display_rgba8(&frame.context(),&viewer)[3].abs_diff(64)<=1);
        for mode in 1..4{
            let a=super::prepare_roto_resident(&frame,Some(&matte),mode,&||false).unwrap();
            let b=super::prepare_roto_resident_viewer(&frame,Some(&matte),mode,&||false).unwrap();
            assert_eq!(read_display_rgba8(&frame.context(),&a),read_display_rgba8(&frame.context(),&b));
        }
        assert_eq!(frame.readback_image().unwrap().pixels,image.pixels);
    }

    #[test]
    #[ignore = "real native GPU preview soft proof"]
    fn native_soft_proof_transforms_straight_color_before_alpha_and_canvas_encoding() {
        use crate::color_finishing::ProofView;
        let image=crate::render::Image{role:crate::render::ImageRole::Color,width:2,height:1,
            time:crate::document::Time::new(0,1).unwrap(),pixels:vec![[0.25,0.1,0.05,0.5],[0.15,1.,0.2,0.5]]};
        let frame=crate::gpu_frame::GpuFrame::upload_image(&image,32,true).unwrap();
        let bg=Some([0.2,0.2,0.2]);
        let old=super::prepare_sized(&frame,2,1,bg,&||false).unwrap();
        let legacy=super::prepare_sized_with_proof(&frame,2,1,bg,ProofView::Legacy,&||false).unwrap();
        assert_eq!(read_display_rgba8(&frame.context(),&old),read_display_rgba8(&frame.context(),&legacy));
        let expected=|a:&[u8],b:&[u8]|{for (x,y) in a.iter().zip(b){assert!(x.abs_diff(*y)<=1,"{a:?} != {b:?}");}};
        let s=super::prepare_sized_with_proof(&frame,2,1,bg,ProofView::Srgb,&||false).unwrap();
        let p=super::prepare_sized_with_proof(&frame,2,1,bg,ProofView::DisplayP3,&||false).unwrap();
        let r=super::prepare_sized_with_proof(&frame,2,1,bg,ProofView::Rec709Gamma24,&||false).unwrap();
        let srgb=read_display_rgba8(&frame.context(),&s);let p3=read_display_rgba8(&frame.context(),&p);let rec=read_display_rgba8(&frame.context(),&r);
        expected(&srgb[..4],&[160,124,108,255]);
        expected(&srgb[4..8],&[137,203,149,255]);
        expected(&p3[4..8],&[161,203,157,255]);
        expected(&rec[..4],&[153,114,99,255]);
        assert_ne!(srgb,p3);assert_ne!(srgb,rec);
        // Detail/cropped viewer shares the same proof transform.
        let detail=super::prepare_viewport_frame_with_proof(&frame,[0.,0.],1.,bg,ProofView::DisplayP3,&||false).unwrap();
        assert_eq!(read_display_rgba8(&frame.context(),&detail),p3);
        assert_eq!(frame.readback_image().unwrap().pixels,image.pixels,"proof must not modify rendered frame");
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn display_pass_composites_in_linear_space_and_writes_srgb_native_texture() {
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.05, 0.025, 0.5]],
        };
        let frame = crate::gpu_frame::GpuFrame::upload_image(&image, 32, false).unwrap();
        let display = super::prepare(&frame, Some([0.2, 0.3, 0.4]), &|| false).unwrap();
        let context = frame.context();
        let stride = 256u32;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU display test readback"),
            size: stride as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("GPU display test readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let actual = mapped[..4].to_vec();
        let linear = [0.2f32, 0.2, 0.225];
        for (channel, value) in linear.into_iter().enumerate() {
            let srgb = if value <= 0.0031308 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };
            let expected = (srgb * 255.0 + 0.5).floor() as u8;
            assert!(
                actual[channel].abs_diff(expected) <= 1,
                "channel {channel}: {} != {expected}",
                actual[channel]
            );
        }
        assert_eq!(actual[3], 255);
        drop(mapped);
        buffer.unmap();

        // Exercise the same egui-wgpu native-texture sampler used by Studio.
        // The sRGB attachment is exposed as UNORM so egui samples gamma-space
        // bytes without applying a second sRGB decode.
        let mut renderer = eframe::egui_wgpu::Renderer::new(
            &context.device,
            wgpu::TextureFormat::Rgba8Unorm,
            Default::default(),
        );
        let native_id = renderer.register_native_texture(
            &context.device,
            display.view(),
            wgpu::FilterMode::Nearest,
        );
        let mut mesh = eframe::egui::epaint::Mesh::with_texture(native_id);
        mesh.vertices = vec![
            eframe::egui::epaint::Vertex {
                pos: eframe::egui::pos2(0.0, 0.0),
                uv: eframe::egui::pos2(0.0, 0.0),
                color: eframe::egui::Color32::WHITE,
            },
            eframe::egui::epaint::Vertex {
                pos: eframe::egui::pos2(1.0, 0.0),
                uv: eframe::egui::pos2(1.0, 0.0),
                color: eframe::egui::Color32::WHITE,
            },
            eframe::egui::epaint::Vertex {
                pos: eframe::egui::pos2(1.0, 1.0),
                uv: eframe::egui::pos2(1.0, 1.0),
                color: eframe::egui::Color32::WHITE,
            },
            eframe::egui::epaint::Vertex {
                pos: eframe::egui::pos2(0.0, 1.0),
                uv: eframe::egui::pos2(0.0, 1.0),
                color: eframe::egui::Color32::WHITE,
            },
        ];
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        let paint_jobs = [eframe::egui::epaint::ClippedPrimitive {
            clip_rect: eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1.0, 1.0),
            ),
            primitive: eframe::egui::epaint::Primitive::Mesh(mesh),
        }];
        let screen = eframe::egui_wgpu::ScreenDescriptor {
            size_in_pixels: [1, 1],
            pixels_per_point: 1.0,
        };
        let egui_target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("egui native-preview sampling test"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let egui_target_view = egui_target.create_view(&Default::default());
        let mut egui_encoder =
            context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("egui native-preview sampling test"),
                });
        let callback_commands = renderer.update_buffers(
            &context.device,
            &context.queue,
            &mut egui_encoder,
            &paint_jobs,
            &screen,
        );
        {
            let pass = egui_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui native-preview sampling test"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &egui_target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), &paint_jobs, &screen);
        }
        let egui_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("egui native-preview readback"),
            size: stride as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        egui_encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &egui_target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &egui_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submissions = callback_commands.into_iter().chain([egui_encoder.finish()]);
        let egui_submission = context.queue.submit(submissions);
        let (sender, receiver) = std::sync::mpsc::channel();
        egui_buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(egui_submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let egui_mapped = egui_buffer.slice(..).get_mapped_range().unwrap();
        assert_eq!(&egui_mapped[..4], actual.as_slice());
        drop(egui_mapped);
        egui_buffer.unmap();
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn display_equal_extent_direct_load_matches_independent_composite_bytes() {
        let source = [
            [0.125, 0.04, 0.02, 0.25],
            [0.0, 0.3, 0.1, 0.5],
            [0.2, 0.1, 0.05, 0.4],
            [0.0, 0.0, 0.0, 0.0],
        ];
        let background = [0.08f32, 0.16, 0.24];
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 2,
            height: 2,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: source.to_vec(),
        };
        let frame = crate::gpu_frame::GpuFrame::upload_image(&image, 32, false).unwrap();
        let display = super::prepare(&frame, Some(background), &|| false).unwrap();
        assert_eq!([display.width(), display.height()], [2, 2]);

        let context = frame.context();
        let stride = 256u32;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Equal-extent display fast-path readback"),
            size: u64::from(stride) * 2,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(2),
                },
            },
            wgpu::Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        for (index, pixel) in source.iter().enumerate() {
            let row = index / 2;
            let column = index % 2;
            let offset = row * stride as usize + column * 4;
            for channel in 0..3 {
                let linear = pixel[channel] + background[channel] * (1.0 - pixel[3]);
                let srgb = if linear <= 0.0031308 {
                    linear * 12.92
                } else {
                    1.055 * linear.powf(1.0 / 2.4) - 0.055
                };
                let expected = (srgb * 255.0 + 0.5).floor() as u8;
                assert!(
                    mapped[offset + channel].abs_diff(expected) <= 1,
                    "pixel {index} channel {channel}: {} != {expected}",
                    mapped[offset + channel]
                );
            }
            assert_eq!(mapped[offset + 3], 255, "pixel {index} alpha");
        }
        drop(mapped);
        buffer.unmap();
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn canvas_display_downsamples_on_gpu_and_preserves_alpha_for_egui_blending() {
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 2,
            height: 2,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
            ],
        };
        let frame = crate::gpu_frame::GpuFrame::upload_image(&image, 32, false).unwrap();
        let display = super::prepare_canvas_sized(&frame, 1, 1, &|| false).unwrap();
        assert_eq!([display.width(), display.height()], [1, 1]);
        let context = frame.context();
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Canvas display color/alpha test readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let pixel = &mapped[..4];
        assert!((pixel[0] as i16 - 117).abs() <= 1);
        assert!((pixel[1] as i16 - 117).abs() <= 1);
        assert!((pixel[2] as i16 - 117).abs() <= 1);
        assert!((pixel[3] as i16 - 191).abs() <= 1);
        drop(mapped);
        buffer.unmap();

        // Exercise native egui sampling and source-over against a checker tile.
        let mut renderer = eframe::egui_wgpu::Renderer::new(
            &context.device,
            wgpu::TextureFormat::Rgba8Unorm,
            Default::default(),
        );
        let native_id = renderer.register_native_texture(
            &context.device,
            display.view(),
            wgpu::FilterMode::Nearest,
        );
        let mut mesh = eframe::egui::epaint::Mesh::with_texture(native_id);
        mesh.vertices = [
            [0.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 1.0, 0.0],
            [1.0, 1.0, 1.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
        ]
        .into_iter()
        .map(|[x, y, u, v]| eframe::egui::epaint::Vertex {
            pos: eframe::egui::pos2(x, y),
            uv: eframe::egui::pos2(u, v),
            color: eframe::egui::Color32::WHITE,
        })
        .collect();
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        let paint_jobs = [eframe::egui::epaint::ClippedPrimitive {
            clip_rect: eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1.0, 1.0),
            ),
            primitive: eframe::egui::epaint::Primitive::Mesh(mesh),
        }];
        let screen = eframe::egui_wgpu::ScreenDescriptor {
            size_in_pixels: [1, 1],
            pixels_per_point: 1.0,
        };
        let target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("egui canvas alpha composite test"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        let mut encoder = context.device.create_command_encoder(&Default::default());
        let callbacks = renderer.update_buffers(
            &context.device,
            &context.queue,
            &mut encoder,
            &paint_jobs,
            &screen,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui canvas alpha composite test"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 118.0 / 255.0,
                            g: 118.0 / 255.0,
                            b: 118.0 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), &paint_jobs, &screen);
        }
        let target_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("egui canvas alpha composite readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target_readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submission = context
            .queue
            .submit(callbacks.into_iter().chain([encoder.finish()]));
        let (sender, receiver) = std::sync::mpsc::channel();
        target_readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let composited = target_readback.slice(..).get_mapped_range().unwrap();
        for channel in 0..3 {
            assert!((composited[channel] as i16 - 147).abs() <= 2);
        }
        assert_eq!(composited[3], 255);

        let data = crate::render::Image {
            role: crate::render::ImageRole::Normal,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.25, 0.125, 0.375, 0.5]],
        };
        let data_frame = crate::gpu_frame::GpuFrame::upload_image(&data, 32, false).unwrap();
        let data_display = super::prepare_canvas_sized(&data_frame, 1, 1, &|| false).unwrap();
        let data_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("egui numeric-data preview readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut data_encoder = context.device.create_command_encoder(&Default::default());
        data_encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: data_display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &data_readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let data_submission = context.queue.submit([data_encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        data_readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(data_submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let data_pixel = data_readback.slice(..).get_mapped_range().unwrap();
        assert_eq!(&data_pixel[..4], &[64, 32, 96, 128]);
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn scaled_main_preview_rounds_odd_dimensions_and_keeps_project_background_opaque() {
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 5,
            height: 3,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.0; 4]; 15],
        };
        let frame = crate::gpu_frame::GpuFrame::upload_image(&image, 32, false).unwrap();
        let display = super::prepare_sized(&frame, 3, 2, Some([0.2, 0.3, 0.4]), &|| false).unwrap();
        assert_eq!((display.width(), display.height()), (3, 2));

        let context = frame.context();
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scaled project-background preview readback"),
            size: 512,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(2),
                },
            },
            wgpu::Extent3d {
                width: 3,
                height: 2,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        for y in 0..2 {
            for x in 0..3 {
                let pixel = &mapped[y * 256 + x * 4..y * 256 + x * 4 + 4];
                assert!((pixel[0] as i16 - 124).abs() <= 1);
                assert!((pixel[1] as i16 - 149).abs() <= 1);
                assert!((pixel[2] as i16 - 170).abs() <= 1);
                assert_eq!(pixel[3], 255);
            }
        }
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn display_rejects_invalid_resident_alpha_with_compact_status() {
        let context = crate::gpu_context::shared().unwrap();
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("invalid-alpha display fixture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pixel = [0.25f32, 0.1, 0.05, 1.1]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixel,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let frame = crate::gpu_frame::GpuFrame::from_texture(
            context,
            Arc::new(texture),
            1,
            1,
            crate::document::Time::new(0, 1).unwrap(),
            crate::render::ImageRole::Color,
            32,
            false,
        )
        .unwrap();
        let error = super::prepare(&frame, None, &|| false).err().unwrap();
        assert_eq!(error.code, "INVALID_IMAGE");
        assert!(error.message.contains("alpha outside [0, 1]"));
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn fitted_display_rejects_invalid_contributors_before_downsampling() {
        let context = crate::gpu_context::shared().unwrap();
        let fixtures = [
            [
                [0.2, 0.1, 0.3, -0.5],
                [0.1, 0.2, 0.3, 1.5],
                [0.4, 0.2, 0.1, 0.5],
                [0.3, 0.2, 0.1, 0.5],
            ],
            [
                [f32::NAN, 0.1, 0.3, 0.5],
                [0.1, 0.2, 0.3, 0.5],
                [0.4, 0.2, 0.1, 0.5],
                [0.3, 0.2, 0.1, 0.5],
            ],
        ];
        for (fixture_index, pixels) in fixtures.into_iter().enumerate() {
            let texture = context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("invalid contributor fitted-display fixture"),
                size: wgpu::Extent3d {
                    width: 2,
                    height: 2,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bytes = pixels
                .into_iter()
                .flat_map(|pixel| pixel.into_iter().flat_map(f32::to_le_bytes))
                .collect::<Vec<_>>();
            context.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(32),
                    rows_per_image: Some(2),
                },
                wgpu::Extent3d {
                    width: 2,
                    height: 2,
                    depth_or_array_layers: 1,
                },
            );
            let frame = crate::gpu_frame::GpuFrame::from_texture(
                context.clone(),
                Arc::new(texture),
                2,
                2,
                crate::document::Time::new(0, 1).unwrap(),
                crate::render::ImageRole::Color,
                32,
                false,
            )
            .unwrap();
            let error = super::prepare_sized(&frame, 1, 1, None, &|| false)
                .err()
                .unwrap_or_else(|| {
                    panic!("fixture {fixture_index} escaped fitted texel validation")
                });
            assert_eq!(error.code, "INVALID_IMAGE");
            assert!(error
                .message
                .contains("nonfinite color or alpha outside [0, 1]"));
        }
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU; exercises HD live-preview display filtering"]
    fn opaque_hd_preview_display_survives_fractional_box_rounding() {
        use crate::{document::Time, gpu_frame::GpuFrame};

        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1920,
            height: 1080,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.19, 0.69, 0.81, 1.0]; 1920 * 1080],
        };
        let frame = GpuFrame::upload_image(&image, 32, false).unwrap();
        for extent in [[682, 384], [1364, 768]] {
            let display = super::prepare_sized(&frame, extent[0], extent[1], None, &|| false)
                .unwrap_or_else(|error| panic!("opaque preview {extent:?} failed: {error}"));
            assert_eq!([display.width(), display.height()], extent);
        }
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn roto_views_render_expected_fractional_alpha_and_matte_pixels() {
        let image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.05, 0.025, 0.5]],
        };
        let frame = crate::gpu_frame::GpuFrame::upload_image(&image, 32, false).unwrap();
        let context = frame.context();
        let read = |display: &super::GpuDisplayTexture| -> [u8; 4] {
            let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("GPU Roto display pixel readback"),
                size: 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = context.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: display.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(1),
                    },
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            let submission = context.queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(std::time::Duration::from_secs(10)),
                })
                .unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = buffer.slice(..).get_mapped_range().unwrap();
            let pixel = mapped[..4].try_into().unwrap();
            drop(mapped);
            buffer.unmap();
            pixel
        };
        let gamma = |linear: f32| {
            if linear <= 0.0031308 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            }
        };
        let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
        let source = [gamma(0.2), gamma(0.1), gamma(0.05)];
        let alpha_matte = crate::roto::Matte {
            width: 1,
            height: 1,
            alpha: vec![0.25],
        };
        let selection = crate::roto::Matte {
            width: 1,
            height: 1,
            alpha: vec![0.75],
        };
        let cases = [
            (
                0,
                None,
                [
                    byte(source[0] * 0.5),
                    byte(source[1] * 0.5),
                    byte(source[2] * 0.5),
                    128,
                ],
            ),
            (
                1,
                Some(&alpha_matte),
                [
                    byte(source[0] * 0.9125 * 0.5),
                    byte((source[1] * 0.9125 + 0.0875) * 0.5),
                    byte(source[2] * 0.9125 * 0.5),
                    128,
                ],
            ),
            (
                2,
                Some(&selection),
                [byte(0.75), byte(0.75), byte(0.75), 255],
            ),
            (
                3,
                Some(&alpha_matte),
                [byte(0.25), byte(0.25), byte(0.25), 255],
            ),
            (4, Some(&alpha_matte), {
                let background = 70.0 / 255.0;
                [
                    byte(source[0] * 0.125 + background * 0.875),
                    byte(source[1] * 0.125 + background * 0.875),
                    byte(source[2] * 0.125 + background * 0.875),
                    255,
                ]
            }),
        ];
        for (view, matte, expected) in cases {
            let display = super::prepare_roto(&frame, matte, view, &|| false).unwrap();
            let actual = read(&display);
            for channel in 0..4 {
                assert!(
                    actual[channel].abs_diff(expected[channel]) <= 1,
                    "Roto view {view}, channel {channel}: {} != {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        let alpha_bytes = (16_384u16).to_le_bytes();
        let selection_bytes = (49_152u16).to_le_bytes();
        let alpha_resident = crate::gpu_roto_matte::finish_luma16(
            1,
            1,
            &alpha_bytes,
            &crate::roto::Finish::default(),
            &|| false,
        )
        .unwrap();
        let selection_resident = crate::gpu_roto_matte::finish_luma16(
            1,
            1,
            &selection_bytes,
            &crate::roto::Finish::default(),
            &|| false,
        )
        .unwrap();
        crate::roto::reset_cpu_finish_reference_calls();
        for view in 0..=4 {
            let matte = match view {
                1 | 3 | 4 => Some(&alpha_resident),
                2 => Some(&selection_resident),
                _ => None,
            };
            let cpu_reference = super::prepare_roto(
                &frame,
                match view {
                    1 | 3 | 4 => Some(&alpha_matte),
                    2 => Some(&selection),
                    _ => None,
                },
                view,
                &|| false,
            )
            .unwrap();
            let resident = super::prepare_roto_resident(&frame, matte, view, &|| false).unwrap();
            assert_eq!(
                read(&resident),
                read(&cpu_reference),
                "resident Roto view {view} must match the explicit CPU display reference"
            );
        }
        assert_eq!(crate::roto::cpu_finish_reference_calls(), 0);
    }
}
