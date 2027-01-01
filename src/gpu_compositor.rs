//! Resident 2D composition operations over shared RGBA32Float frames.
//!
//! CPU layer renderers may still produce a contribution, but the canvas stays
//! GPU-resident while layers are blended. Callers read back only at a CPU
//! boundary such as export encoding or an unsupported scene stage.

use crate::{
    document::Time,
    error,
    gpu_context::{self, GpuContext},
    gpu_frame::{create_frame_texture, GpuFrame},
    render::{Image, ImageRole},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

#[cfg(test)]
thread_local! {
    static CANVAS_ZERO_UPLOAD_BYTES_AVOIDED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_canvas_zero_upload_bytes_avoided() {
    CANVAS_ZERO_UPLOAD_BYTES_AVOIDED.with(|value| value.set(0));
}

#[cfg(test)]
pub(crate) fn take_canvas_zero_upload_bytes_avoided() -> u64 {
    CANVAS_ZERO_UPLOAD_BYTES_AVOIDED.with(|value| value.replace(0))
}

const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;
const SOLID_COLOR_WGSL: &str = r#"
struct Params { color: vec4<f32>, opacity: f32, _pad0: f32, _pad1: f32, _pad2: f32 }
@group(0) @binding(0) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(1) var<uniform> params: Params;
@compute @workgroup_size(1, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x != 0u || gid.y != 0u { return; }
  let alpha = params.color.a * params.opacity;
  textureStore(destination, vec2<i32>(0, 0), vec4<f32>(params.color.rgb * alpha, alpha));
}
"#;
const AVERAGE_WGSL: &str = r#"
struct Params { width:u32, height:u32, weight:f32, has_previous:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var previous:texture_2d<f32>;
@group(0) @binding(2) var destination:texture_storage_2d<rgba32float,write>;
@group(0) @binding(3) var<uniform> params:Params;
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
  if gid.x>=params.width||gid.y>=params.height{return;}
  let p=vec2<i32>(gid.xy);
  var value=textureLoad(source,p,0)*params.weight;
  if params.has_previous!=0u { value+=textureLoad(previous,p,0); }
  textureStore(destination,p,value);
}
"#;
const BLEND_WGSL: &str = r#"
struct Params { width:u32, height:u32, depth:u32, mode:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var destination:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var backdrop:texture_2d<f32>;

fn expanded_blend(s0:f32,d0:f32,mode:u32)->f32 {
  let s=clamp(s0,0.0,1.0); let d=clamp(d0,0.0,1.0);
  switch mode {
    case 6500u: {
      if s<=0.5 { return d-(1.0-2.0*s)*d*(1.0-d); }
      var curve=sqrt(d);
      if d<=0.25 { curve=((16.0*d-12.0)*d+4.0)*d; }
      return d+(2.0*s-1.0)*(curve-d);
    }
    case 6501u: { return select(2.0*s*d,1.0-2.0*(1.0-s)*(1.0-d),s>0.5); }
    case 6502u: {
      if d<=0.0 { return 0.0; }
      if s>=1.0 { return 1.0; }
      return min(1.0,d/(1.0-s));
    }
    case 6503u: {
      if d>=1.0 { return 1.0; }
      if s<=0.0 { return 0.0; }
      return 1.0-min(1.0,(1.0-d)/s);
    }
    default: { return s+d-2.0*s*d; }
  }
}
fn composite_pixel(dst:vec4<f32>, src:vec4<f32>)->vec4<f32> {
  let a=src.a; let b=dst.a;
  if params.mode==0u { return src+dst*(1.0-a); }
  var result=vec4<f32>(0.0,0.0,0.0,a+b*(1.0-a));
  for(var i=0u;i<3u;i=i+1u){
    let s=select(0.0,src[i]/a,a>0.0);
    let d=select(0.0,dst[i]/b,b>0.0);
    var mixed=s;
    switch params.mode {
      case 1u: { mixed=s*d; }
      case 2u: { mixed=s+d-s*d; }
      case 3u: { mixed=select(2.0*s*d,1.0-2.0*(1.0-s)*(1.0-d),d>0.5); }
      case 4u: { mixed=min(s+d,1.0); }
      case 5u: { mixed=max(d-s,0.0); }
      case 6u: { mixed=abs(d-s); }
      case 7u: { mixed=min(s,d); }
      case 8u: { mixed=max(s,d); }
      case 6500u: { mixed=expanded_blend(s,d,6500u); }
      case 6501u: { mixed=expanded_blend(s,d,6501u); }
      case 6502u: { mixed=expanded_blend(s,d,6502u); }
      case 6503u: { mixed=expanded_blend(s,d,6503u); }
      case 6504u: { mixed=expanded_blend(s,d,6504u); }
      default: {}
    }
    result[i]=src[i]*(1.0-b)+dst[i]*(1.0-a)+a*b*mixed;
  }
  return result;
}
fn quantize_pixel(value:vec4<f32>)->vec4<f32> {
  if params.depth==32u { return value; }
  let levels=select(65535.0,255.0,params.depth==8u);
  let old_alpha=clamp(value.a,0.0,1.0);
  let alpha=floor(old_alpha*levels+0.5)/levels;
  var result=vec4<f32>(0.0,0.0,0.0,alpha);
  for(var i=0u;i<3u;i=i+1u){
    var straight=0.0;
    if old_alpha>0.0 { straight=value[i]/old_alpha; }
    result[i]=floor(clamp(straight,0.0,1.0)*levels+0.5)/levels*alpha;
  }
  return result;
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
  if gid.x>=params.width||gid.y>=params.height{return;}
  let p=vec2<i32>(gid.xy);
  let out=quantize_pixel(composite_pixel(textureLoad(backdrop,p,0),textureLoad(source,p,0)));
  textureStore(destination,p,out);
}
"#;

const SOURCE_LAYER_WGSL: &str = r#"
struct Params {
  canvas: vec4<u32>, // width, height, depth, reserved
  source: vec4<u32>, // width, height, reserved, reserved
  row0: vec4<f32>, // inverse affine row 0
  row1: vec4<f32>, // inverse affine row 1
  material: vec4<f32>, // local width, local height, opacity, reserved
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn quantize(value: vec4<f32>) -> vec4<f32> {
  if params.canvas.z == 32u { return value; }
  let levels = select(65535.0, 255.0, params.canvas.z == 8u);
  let old_alpha = clamp(value.a, 0.0, 1.0);
  let alpha = floor(old_alpha * levels + 0.5) / levels;
  var result = vec4<f32>(0.0, 0.0, 0.0, alpha);
  for (var channel = 0u; channel < 3u; channel += 1u) {
    var straight = 0.0;
    if old_alpha > 0.0 { straight = value[channel] / old_alpha; }
    result[channel] = floor(clamp(straight, 0.0, 1.0) * levels + 0.5) / levels * alpha;
  }
  return result;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.canvas.x || gid.y >= params.canvas.y { return; }
  let screen = vec2<f32>(gid.xy) + vec2<f32>(0.5);
  let local = vec2<f32>(dot(params.row0.xyz, vec3<f32>(screen, 1.0)),
                        dot(params.row1.xyz, vec3<f32>(screen, 1.0)));
  if params.material.w < 0.5 &&
     (local.x < 0.0 || local.y < 0.0 ||
      local.x >= params.material.x || local.y >= params.material.y) {
    textureStore(destination, vec2<i32>(gid.xy), vec4<f32>(0.0));
    return;
  }
  var sample_xy = vec2<u32>(0u);
  if params.material.w < 0.5 {
    sample_xy = vec2<u32>(floor(local / params.material.xy * vec2<f32>(params.source.xy)));
    sample_xy = min(sample_xy, params.source.xy - vec2<u32>(1u));
  }
  var color = textureLoad(source, vec2<i32>(sample_xy), 0);
  color *= params.material.z;
  textureStore(destination, vec2<i32>(gid.xy), quantize(color));
}
"#;

// Fuses the nearest source-to-composition affine pass with the following
// source-over/blend pass. Keep the source quantization before compositing and
// the output quantization after it: both boundaries are observable at 8/16bpc.
const SOURCE_BLEND_WGSL: &str = r#"
struct Params {
  canvas: vec4<u32>, // width, height, depth, blend mode
  source: vec4<u32>, // width, height, reserved, reserved
  row0: vec4<f32>, // inverse affine row 0
  row1: vec4<f32>, // inverse affine row 1
  material: vec4<f32>, // local width, local height, opacity, reserved
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var backdrop: texture_2d<f32>;

fn quantize(value: vec4<f32>) -> vec4<f32> {
  if params.canvas.z == 32u { return value; }
  let levels = select(65535.0, 255.0, params.canvas.z == 8u);
  let old_alpha = clamp(value.a, 0.0, 1.0);
  let alpha = floor(old_alpha * levels + 0.5) / levels;
  var result = vec4<f32>(0.0, 0.0, 0.0, alpha);
  for (var channel = 0u; channel < 3u; channel += 1u) {
    var straight = 0.0;
    if old_alpha > 0.0 { straight = value[channel] / old_alpha; }
    result[channel] = floor(clamp(straight, 0.0, 1.0) * levels + 0.5) / levels * alpha;
  }
  return result;
}


fn expanded_blend(s0:f32,d0:f32,mode:u32)->f32 {
  let s=clamp(s0,0.0,1.0); let d=clamp(d0,0.0,1.0);
  switch mode {
    case 6500u: {
      if s<=0.5 { return d-(1.0-2.0*s)*d*(1.0-d); }
      var curve=sqrt(d);
      if d<=0.25 { curve=((16.0*d-12.0)*d+4.0)*d; }
      return d+(2.0*s-1.0)*(curve-d);
    }
    case 6501u: { return select(2.0*s*d,1.0-2.0*(1.0-s)*(1.0-d),s>0.5); }
    case 6502u: {
      if d<=0.0 { return 0.0; }
      if s>=1.0 { return 1.0; }
      return min(1.0,d/(1.0-s));
    }
    case 6503u: {
      if d>=1.0 { return 1.0; }
      if s<=0.0 { return 0.0; }
      return 1.0-min(1.0,(1.0-d)/s);
    }
    default: { return s+d-2.0*s*d; }
  }
}
fn composite_pixel(dst: vec4<f32>, src: vec4<f32>) -> vec4<f32> {
  let a = src.a;
  let b = dst.a;
  if params.canvas.w == 0u { return src + dst * (1.0 - a); }
  var result = vec4<f32>(0.0, 0.0, 0.0, a + b * (1.0 - a));
  for (var channel = 0u; channel < 3u; channel += 1u) {
    let s = select(0.0, src[channel] / a, a > 0.0);
    let d = select(0.0, dst[channel] / b, b > 0.0);
    var mixed = s;
    switch params.canvas.w {
      case 1u: { mixed = s * d; }
      case 2u: { mixed = s + d - s * d; }
      case 3u: { mixed = select(2.0 * s * d, 1.0 - 2.0 * (1.0 - s) * (1.0 - d), d > 0.5); }
      case 4u: { mixed = min(s + d, 1.0); }
      case 5u: { mixed = max(d - s, 0.0); }
      case 6u: { mixed = abs(d - s); }
      case 7u: { mixed = min(s, d); }
      case 8u: { mixed = max(s, d); }
      case 6500u: { mixed=expanded_blend(s,d,6500u); }
      case 6501u: { mixed=expanded_blend(s,d,6501u); }
      case 6502u: { mixed=expanded_blend(s,d,6502u); }
      case 6503u: { mixed=expanded_blend(s,d,6503u); }
      case 6504u: { mixed=expanded_blend(s,d,6504u); }
      default: {}
    }
    result[channel] = src[channel] * (1.0 - b) + dst[channel] * (1.0 - a) + a * b * mixed;
  }
  return result;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.canvas.x || gid.y >= params.canvas.y { return; }
  let screen = vec2<f32>(gid.xy) + vec2<f32>(0.5);
  let local = vec2<f32>(dot(params.row0.xyz, vec3<f32>(screen, 1.0)),
                        dot(params.row1.xyz, vec3<f32>(screen, 1.0)));
  var layer = vec4<f32>(0.0);
  if local.x >= 0.0 && local.y >= 0.0 &&
     local.x < params.material.x && local.y < params.material.y {
    let sample_xy = vec2<u32>(floor(local / params.material.xy * vec2<f32>(params.source.xy)));
    let source_pixel = textureLoad(source, vec2<i32>(min(sample_xy, params.source.xy - vec2<u32>(1u))), 0);
    layer = quantize(source_pixel * params.material.z);
  }
  let p = vec2<i32>(gid.xy);
  let output = quantize(composite_pixel(textureLoad(backdrop, p, 0), layer));
  textureStore(destination, p, output);
}
"#;

const ROTO_MATTE_WGSL: &str = r#"
struct Params {
  canvas: vec4<u32>, // width, height, depth, reserved
  matte: vec4<u32>, // width, height, reserved, reserved
  row0: vec4<f32>, // inverse affine row 0
  row1: vec4<f32>, // inverse affine row 1
  material: vec4<f32>, // local width, local height, effect amount, reserved
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var matte: texture_2d<f32>;
@group(0) @binding(2) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var<uniform> params: Params;

fn coverage(uv: vec2<f32>) -> f32 {
  let max_pixel = vec2<f32>(params.matte.xy) - vec2<f32>(1.0);
  let sample_xy = clamp(uv * vec2<f32>(params.matte.xy) - vec2<f32>(0.5), vec2<f32>(0.0), max_pixel);
  let p0 = vec2<u32>(floor(sample_xy));
  let p1 = min(p0 + vec2<u32>(1u), params.matte.xy - vec2<u32>(1u));
  let f = fract(sample_xy);
  let a = textureLoad(matte, vec2<i32>(p0), 0).r;
  let base = vec2<i32>(p0);
  let b = textureLoad(matte, base + vec2<i32>(1, 0), 0).r;
  let c = textureLoad(matte, base + vec2<i32>(0, 1), 0).r;
  let d = textureLoad(matte, vec2<i32>(p1), 0).r;
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn quantize(value: vec4<f32>) -> vec4<f32> {
  if params.canvas.z == 32u { return value; }
  let levels = select(65535.0, 255.0, params.canvas.z == 8u);
  let old_alpha = clamp(value.a, 0.0, 1.0);
  let alpha = floor(old_alpha * levels + 0.5) / levels;
  var result = vec4<f32>(0.0, 0.0, 0.0, alpha);
  for (var channel = 0u; channel < 3u; channel += 1u) {
    var straight = 0.0;
    if old_alpha > 0.0 { straight = value[channel] / old_alpha; }
    result[channel] = floor(clamp(straight, 0.0, 1.0) * levels + 0.5) / levels * alpha;
  }
  return result;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.canvas.x || gid.y >= params.canvas.y { return; }
  let screen = vec2<f32>(gid.xy) + vec2<f32>(0.5);
  let local = vec2<f32>(dot(params.row0.xyz, vec3<f32>(screen, 1.0)),
                        dot(params.row1.xyz, vec3<f32>(screen, 1.0)));
  var mask = 0.0;
  if local.x >= 0.0 && local.y >= 0.0 &&
     local.x < params.material.x && local.y < params.material.y {
    mask = coverage(local / params.material.xy);
  }
  let amount = clamp(params.material.z, 0.0, 1.0);
  let factor = 1.0 - amount + amount * mask;
  let value = textureLoad(source, vec2<i32>(gid.xy), 0) * factor;
  textureStore(destination, vec2<i32>(gid.xy), quantize(value));
}
"#;

static PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SOLID_COLOR_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SOURCE_LAYER_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static REGION_SOURCE_BLEND_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SOURCE_BLEND_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static ROTO_MATTE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "GPU_COMPOSITOR_ERROR",
        "gpu-compositor",
        &message.to_string(),
    )
}

/// Generate a premultiplied constant-color source directly into a resident
/// 1×1 frame. The scalar color and opacity stay parameters; no CPU pixel image
/// or upload buffer is created.
pub(crate) fn solid_color_source_frame(
    color: [f64; 4],
    opacity: f64,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if color.iter().any(|value| !value.is_finite())
        || !opacity.is_finite()
        || !(0.0..=1.0).contains(&opacity)
        || !(0.0..=1.0).contains(&color[3])
        || !matches!(depth, 8 | 16 | 32)
    {
        return Err(error(
            "INVALID_VALUE",
            "solid source",
            "color must be finite, alpha and opacity must be in [0, 1], and depth must be 8, 16, or 32",
        ));
    }
    time.validated()?;
    let color_f32 = color.map(|value| value as f32);
    let opacity_f32 = opacity as f32;
    if color_f32.iter().any(|value| !value.is_finite()) || !opacity_f32.is_finite() {
        return Err(error(
            "INVALID_VALUE",
            "solid source",
            "color and opacity must fit finite f32 shader values",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "solid source",
            "render canceled",
        ));
    }
    let context = gpu_context::shared().map_err(fail)?;
    // Reserve RGBA32F texel and uniform bytes before allocating either. This
    // is the logical allocation size, not a claim about driver residency.
    let mut reservation =
        context.reserve_transient(16 + 32, "constant-color source texel and parameters")?;
    let pipeline = solid_color_pipeline(&context)?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "solid source",
            "render canceled",
        ));
    }
    let output = Arc::new(create_frame_texture(
        &context,
        1,
        1,
        "GPU constant-color source",
    ));
    let output_view = output.create_view(&Default::default());
    let params = color_f32
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .chain(opacity_f32.to_le_bytes())
        .chain([0u8; 12])
        .collect::<Vec<_>>();
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU constant-color source parameters"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU constant-color source"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU constant-color source pass"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("source/constant-color");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU constant-color source pass"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    GpuFrame::from_texture(context, output, 1, 1, time, ImageRole::Color, depth, hdr)
}

fn solid_color_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = SOLID_COLOR_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("solid-color pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU constant-color source shader"),
            source: wgpu::ShaderSource::Wgsl(SOLID_COLOR_WGSL.into()),
        });
    let pipeline = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("GPU constant-color source pipeline"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(fail(failure));
    }
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

fn pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let bgl = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("2D compositor ABI"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(16),
                    },
                    count: None,
                },
                texture_entry(3),
            ],
        });
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("2D compositor ABI"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("2D compositor"),
            source: wgpu::ShaderSource::Wgsl(BLEND_WGSL.into()),
        });
    let pipeline = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("2D compositor"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(fail(failure));
    }
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

/// Average compatible resident frames on the GPU without reading any sample
/// back to CPU memory. Inputs remain immutable; the returned frame owns a
/// separate output texture.
pub fn average_frames(
    frames: &[GpuFrame],
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let Some(first) = frames.first() else {
        return Err(fail("cannot average an empty frame list"));
    };
    let mut averager = GpuFrameAverager::new(
        first.context(),
        first.width(),
        first.height(),
        time,
        depth,
        hdr,
        frames.len(),
    )?;
    for frame in frames {
        averager.push(frame, cancelled)?;
    }
    averager.finish()
}

/// Incremental GPU-only sample averaging. Two accumulator textures are reused
/// and the queue is fenced every four inputs so temporary rendered samples do
/// not accumulate without bound in GPU memory.
pub struct GpuFrameAverager {
    context: Arc<GpuContext>,
    current: Arc<wgpu::Texture>,
    scratch: Arc<wgpu::Texture>,
    width: u32,
    height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    expected: usize,
    pushed: usize,
}

impl GpuFrameAverager {
    pub fn new(
        context: Arc<GpuContext>,
        width: u32,
        height: u32,
        time: Time,
        depth: u8,
        hdr: bool,
        expected: usize,
    ) -> Result<Self> {
        let device_limits = context.device.limits();
        if expected == 0
            || expected > 32
            || !matches!(depth, 8 | 16 | 32)
            || width == 0
            || height == 0
            || width > device_limits.max_texture_dimension_2d
            || height > device_limits.max_texture_dimension_2d
            || (width as u64)
                .checked_mul(height as u64)
                .and_then(|pixels| pixels.checked_mul(16))
                .is_none_or(|bytes| bytes > MAX_IMAGE_BYTES)
        {
            return Err(fail("invalid average sample count or precision"));
        }
        let time = time.validated().map_err(fail)?;
        let current = Arc::new(create_frame_texture(
            &context,
            width,
            height,
            "frame average A",
        ));
        let scratch = Arc::new(create_frame_texture(
            &context,
            width,
            height,
            "frame average B",
        ));
        Ok(Self {
            context,
            current,
            scratch,
            width,
            height,
            time,
            depth,
            hdr,
            expected,
            pushed: 0,
        })
    }

    pub fn push(&mut self, frame: &GpuFrame, cancelled: &dyn Fn() -> bool) -> Result<()> {
        if self.pushed >= self.expected
            || frame.width() != self.width
            || frame.height() != self.height
            || frame.role() != ImageRole::Color
            || frame.depth() != self.depth
            || frame.hdr() != self.hdr
            || !Arc::ptr_eq(&self.context, &frame.context())
        {
            return Err(fail("average input has incompatible metadata or device"));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled",
            ));
        }
        let pipeline = average_pipeline(&self.context)?;
        let source_view = frame.texture().create_view(&Default::default());
        let previous_view = self.current.create_view(&Default::default());
        let destination_view = self.scratch.create_view(&Default::default());
        let uniform = [self.width, self.height]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .chain((1.0f32 / self.expected as f32).to_le_bytes())
            .chain(u32::from(self.pushed > 0).to_le_bytes())
            .collect::<Vec<_>>();
        let uniform_buffer =
            self.context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("resident frame average parameters"),
                    contents: &uniform,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
        let bind_group = self
            .context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("resident frame average"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&previous_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&destination_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                ],
            });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("resident frame average pass"),
                });
        let timestamp_token = self
            .context
            .compute_pass_timestamp_writes("compositor/frame-average");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("resident frame average pass"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
        }
        self.context.queue.submit([encoder.finish()]);
        std::mem::swap(&mut self.current, &mut self.scratch);
        self.pushed += 1;
        if self.pushed.is_multiple_of(4) {
            frame.wait_for_gpu_completion()?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<GpuFrame> {
        if self.pushed != self.expected {
            return Err(fail("average sample count does not match its declaration"));
        }
        GpuFrame::from_texture(
            self.context,
            self.current,
            self.width,
            self.height,
            self.time,
            ImageRole::Color,
            self.depth,
            self.hdr,
        )
    }
}

fn average_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    static CACHE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut cache = cache
        .lock()
        .map_err(|_| fail("average pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resident frame average shader"),
            source: wgpu::ShaderSource::Wgsl(AVERAGE_WGSL.into()),
        });
    let pipeline = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("resident frame average pipeline"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(fail(failure));
    }
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn source_layer_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = SOURCE_LAYER_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("source-layer pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU affine source layer ABI"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(80),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU affine source layer ABI"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU affine source layer"),
            source: wgpu::ShaderSource::Wgsl(SOURCE_LAYER_WGSL.into()),
        });
    let pipeline = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("GPU affine source layer"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(fail(failure));
    }
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

// Separate region-only variant retains byte-identical default shader and ABI.
// Original integer comp pixel is added before conversion to float; do not
// offset the affine matrix (different f32 rounding at sample boundaries).
fn region_affine_source_shader()->String{
    SOURCE_BLEND_WGSL.replace("vec2<f32>(gid.xy) + vec2<f32>(0.5)",
        "vec2<f32>(gid.xy + params.source.zw) + vec2<f32>(0.5)")
}
fn source_blend_pipeline(context: &GpuContext,region:bool) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = if region { &REGION_SOURCE_BLEND_PIPELINE } else { &SOURCE_BLEND_PIPELINE }.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("source-blend pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU affine source plus blend ABI"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(80),
                    },
                    count: None,
                },
                texture_entry(3),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU affine source plus blend ABI"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU affine source plus blend"),
            source: wgpu::ShaderSource::Wgsl(if region { region_affine_source_shader().into() } else { SOURCE_BLEND_WGSL.into() }),
        });
    let pipeline = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("GPU affine source plus blend"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(fail(failure));
    }
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

fn roto_matte_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = ROTO_MATTE_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("Roto matte pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("resident Roto matte ABI"),
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(80),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resident Roto matte pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resident Roto matte shader"),
            source: wgpu::ShaderSource::Wgsl(ROTO_MATTE_WGSL.into()),
        });
    let created = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("resident Roto matte pipeline"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail(validation));
    }
    *cache = Some(created.clone());
    Ok(created)
}

/// Apply an already-refined scalar Roto mask to a resident layer contribution.
/// The refined mask is uploaded once; transform, interpolation, effect amount,
/// and pixel multiplication run on the GPU.
pub fn apply_roto_matte(
    input: &GpuFrame,
    matte: &crate::roto::Matte,
    inverse: crate::parenting::Matrix,
    material_size: [f64; 2],
    amount: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let context = input.context();
    let device_limits = context.device.limits();
    let mask_len = (matte.width as usize)
        .checked_mul(matte.height as usize)
        .ok_or_else(|| fail("Roto matte size overflow"))?;
    let mask_bytes = (mask_len as u64)
        .checked_mul(4)
        .ok_or_else(|| fail("Roto matte byte size overflow"))?;
    if matte.width == 0
        || matte.height == 0
        || matte.width > device_limits.max_texture_dimension_2d
        || matte.height > device_limits.max_texture_dimension_2d
        || matte.alpha.len() != mask_len
        || mask_bytes > MAX_IMAGE_BYTES
        || !material_size
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
        || !amount.is_finite()
        || !(0.0..=1.0).contains(&amount)
        || !inverse.iter().all(|value| value.is_finite())
    {
        return Err(fail("invalid Roto matte dimensions or transform"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "Roto matte", "render canceled"));
    }
    let matte_texture = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("refined Roto coverage"),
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
    });
    let mut matte_data = Vec::with_capacity(mask_len.saturating_mul(4));
    for alpha in &matte.alpha {
        if !alpha.is_finite() || !(0.0..=1.0).contains(alpha) {
            return Err(fail("Roto matte contains invalid coverage"));
        }
        matte_data.extend_from_slice(&alpha.to_le_bytes());
    }
    context.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &matte_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &matte_data,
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
    apply_roto_matte_texture(
        input,
        &matte_texture,
        RotoMatteTextureParams {
            matte_width: matte.width,
            matte_height: matte.height,
            inverse,
            material_size,
            amount,
        },
        cancelled,
    )
    .map(|(frame, _)| frame)
}

/// Apply a Roto finish texture that was produced on the shared GPU. The matte
/// reservation is attached to the consuming submission before the local frame
/// wrapper can be dropped.
pub fn apply_roto_matte_resident(
    input: &GpuFrame,
    matte: &crate::gpu_roto_matte::GpuRotoMatte,
    inverse: crate::parenting::Matrix,
    material_size: [f64; 2],
    amount: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !Arc::ptr_eq(&input.context(), &matte.context()) {
        return Err(fail("Roto matte belongs to a different GPU context"));
    }
    let texture = matte.texture();
    let (frame, submission) = apply_roto_matte_texture(
        input,
        &texture,
        RotoMatteTextureParams {
            matte_width: matte.width(),
            matte_height: matte.height(),
            inverse,
            material_size,
            amount,
        },
        cancelled,
    )?;
    matte.track_transient_submission(&submission);
    Ok(frame)
}

struct RotoMatteTextureParams {
    matte_width: u32,
    matte_height: u32,
    inverse: crate::parenting::Matrix,
    material_size: [f64; 2],
    amount: f64,
}

fn apply_roto_matte_texture(
    input: &GpuFrame,
    matte_texture: &wgpu::Texture,
    params: RotoMatteTextureParams,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, wgpu::SubmissionIndex)> {
    let RotoMatteTextureParams {
        matte_width,
        matte_height,
        inverse,
        material_size,
        amount,
    } = params;
    let context = input.context();
    let device_limits = context.device.limits();
    if matte_width == 0
        || matte_height == 0
        || matte_width > device_limits.max_texture_dimension_2d
        || matte_height > device_limits.max_texture_dimension_2d
        || !material_size
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
        || !amount.is_finite()
        || !(0.0..=1.0).contains(&amount)
        || !inverse.iter().all(|value| value.is_finite())
    {
        return Err(fail("invalid resident Roto matte dimensions or transform"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "Roto matte", "render canceled"));
    }
    let pipeline = roto_matte_pipeline(&context)?;
    let output = Arc::new(create_frame_texture(
        &context,
        input.width(),
        input.height(),
        "Roto-matted layer contribution",
    ));
    let source_view = input.texture().create_view(&Default::default());
    let matte_view = matte_texture.create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let mut params = Vec::with_capacity(80);
    for value in [input.width(), input.height(), u32::from(input.depth()), 0] {
        params.extend_from_slice(&value.to_le_bytes());
    }
    for value in [matte_width, matte_height, 0, 0] {
        params.extend_from_slice(&value.to_le_bytes());
    }
    for value in [inverse[0], inverse[2], inverse[4], 0.0] {
        params.extend_from_slice(&(value as f32).to_le_bytes());
    }
    for value in [inverse[1], inverse[3], inverse[5], 0.0] {
        params.extend_from_slice(&(value as f32).to_le_bytes());
    }
    for value in [material_size[0], material_size[1], amount, 0.0] {
        params.extend_from_slice(&(value as f32).to_le_bytes());
    }
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Roto matte parameters"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Roto matte bind group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&matte_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Roto matte dispatch"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("compositor/roto-matte");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Roto matte dispatch"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(input.width().div_ceil(8), input.height().div_ceil(8), 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "Roto matte", "render canceled"));
    }
    let frame = GpuFrame::from_texture(
        context,
        output,
        input.width(),
        input.height(),
        input.time(),
        input.role(),
        input.depth(),
        input.hdr(),
    )?;
    Ok((frame, submission))
}

/// Affine-sample a raw raster into a full composition-sized layer frame.
/// This mirrors the source sampling, transform and opacity stage that runs
/// before layer effects in the CPU renderer.
pub struct SourceLayerRenderParams<'a> {
    pub width: u32,
    pub height: u32,
    pub inverse: [f64; 6],
    pub local_size: [f64; 2],
    pub opacity: f64,
    pub time: Time,
    pub depth: u8,
    pub hdr: bool,
    pub cancelled: &'a dyn Fn() -> bool,
}

pub fn render_source_layer_frame(
    source: &GpuFrame,
    params: SourceLayerRenderParams<'_>,
) -> Result<GpuFrame> {
    render_source_layer_frame_mode(source, params, false)
}

fn render_source_layer_frame_mode(
    source: &GpuFrame,
    params: SourceLayerRenderParams<'_>,
    solid_shape_fringe: bool,
) -> Result<GpuFrame> {
    let SourceLayerRenderParams {
        width,
        height,
        inverse,
        local_size,
        opacity,
        time,
        depth,
        hdr,
        cancelled,
    } = params;
    let context = source.context();
    let device_limits = context.device.limits();
    if !source.role().is_color()
        || !matches!(depth, 8 | 16 | 32)
        || width == 0
        || height == 0
        || width > device_limits.max_texture_dimension_2d
        || height > device_limits.max_texture_dimension_2d
        || inverse
            .iter()
            .any(|value| !value.is_finite() || value.abs() > f32::MAX as f64)
        || local_size
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0 || *value > f32::MAX as f64)
        || !opacity.is_finite()
        || !(0.0..=1.0).contains(&opacity)
    {
        return Err(fail("invalid affine source layer metadata"));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-compositor",
            "render canceled",
        ));
    }
    let pipeline = source_layer_pipeline(&context)?;
    let output = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "GPU source layer",
    ));
    let mut uniform = Vec::with_capacity(80);
    for value in [
        width,
        height,
        depth as u32,
        0,
        source.width(),
        source.height(),
        0,
        0,
    ] {
        uniform.extend_from_slice(&value.to_le_bytes());
    }
    for value in [
        inverse[0], inverse[2], inverse[4], 0.0, inverse[1], inverse[3], inverse[5], 0.0,
    ] {
        uniform.extend_from_slice(&(value as f32).to_le_bytes());
    }
    for value in [
        local_size[0],
        local_size[1],
        opacity,
        f64::from(u8::from(solid_shape_fringe)),
    ] {
        uniform.extend_from_slice(&(value as f32).to_le_bytes());
    }
    let uniform_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU source layer parameters"),
            contents: &uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let source_view = source.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU source layer"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU affine source layer"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("source/affine-layer");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU affine source layer"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-compositor",
            "render canceled",
        ));
    }
    context.queue.submit([encoder.finish()]);
    record_source_layer_extent(width, height);
    GpuFrame::from_texture(
        context,
        output,
        width,
        height,
        time,
        ImageRole::Color,
        depth,
        hdr,
    )
}

/// Render a source layer directly into a reduced target extent while keeping
/// the inverse transform expressed in authored composition coordinates.
pub fn render_source_layer_frame_on_target(
    source: &GpuFrame,
    authored: [u32; 2],
    target: [u32; 2],
    params: SourceLayerRenderParams<'_>,
) -> Result<GpuFrame> {
    render_source_layer_frame_on_target_mode(source, authored, target, params, false)
}

/// Render a trusted 1×1 solid source for a shaped layer directly into a reduced
/// target. The shape mask owns the edge coverage, so a target pixel center just
/// outside the local rectangle must still receive the solid color before the
/// mask is applied. All other callers keep the half-open source bounds test.
pub(crate) fn render_solid_shape_source_layer_frame_on_target(
    source: &GpuFrame,
    authored: [u32; 2],
    target: [u32; 2],
    params: SourceLayerRenderParams<'_>,
) -> Result<GpuFrame> {
    if (source.width(), source.height()) != (1, 1) {
        return Err(fail("solid shape fringe requires a trusted 1×1 source"));
    }
    render_source_layer_frame_on_target_mode(source, authored, target, params, true)
}

fn render_source_layer_frame_on_target_mode(
    source: &GpuFrame,
    authored: [u32; 2],
    target: [u32; 2],
    params: SourceLayerRenderParams<'_>,
    solid_shape_fringe: bool,
) -> Result<GpuFrame> {
    if authored.contains(&0) || target.contains(&0) {
        return Err(fail("invalid preview sampling domain"));
    }
    if solid_shape_fringe && (source.width(), source.height()) != (1, 1) {
        return Err(fail("solid shape fringe requires a trusted 1×1 source"));
    }
    let sx = f64::from(authored[0]) / f64::from(target[0]);
    let sy = f64::from(authored[1]) / f64::from(target[1]);
    let target_inverse = [
        params.inverse[0] * sx,
        params.inverse[1] * sx,
        params.inverse[2] * sy,
        params.inverse[3] * sy,
        params.inverse[4],
        params.inverse[5],
    ];
    render_source_layer_frame_mode(
        source,
        SourceLayerRenderParams {
            width: target[0],
            height: target[1],
            inverse: target_inverse,
            ..params
        },
        solid_shape_fringe,
    )
}

pub struct GpuCanvas {
    context: Arc<GpuContext>,
    current: Arc<wgpu::Texture>,
    alternate: Arc<wgpu::Texture>,
    width: u32,
    height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    layers: u32,
}

thread_local! {
    static CANVAS_EXTENT_REPORTS: std::cell::RefCell<Vec<(u32, u32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static SOURCE_LAYER_EXTENT_REPORTS: std::cell::RefCell<SourceLayerExtentReports> =
        const { std::cell::RefCell::new((false, Vec::new(), 0)) };
}

type SourceLayerExtentReports = (bool, Vec<(u32, u32)>, u64);

const SOURCE_LAYER_EXTENT_REPORT_LIMIT: usize = 256;

fn record_source_layer_extent(width: u32, height: u32) {
    SOURCE_LAYER_EXTENT_REPORTS.with(|reports| {
        let mut reports = reports.borrow_mut();
        if !reports.0 {
            return;
        }
        if reports.1.len() < SOURCE_LAYER_EXTENT_REPORT_LIMIT {
            reports.1.push((width, height));
        } else {
            reports.2 = reports.2.saturating_add(1);
        }
    });
}

/// Clear bounded caller-thread evidence for actual source-layer dispatch sizes.
pub fn clear_source_layer_extent_reports() {
    SOURCE_LAYER_EXTENT_REPORTS.with(|reports| *reports.borrow_mut() = (true, Vec::new(), 0));
}

/// Take source-layer dispatch extents and the number omitted at the cap.
pub fn take_source_layer_extent_reports() -> (Vec<(u32, u32)>, u64) {
    SOURCE_LAYER_EXTENT_REPORTS.with(|reports| {
        let mut reports = reports.borrow_mut();
        reports.0 = false;
        (
            std::mem::take(&mut reports.1),
            std::mem::take(&mut reports.2),
        )
    })
}

/// Clear process-local canvas allocation dimensions before a render.
pub fn clear_canvas_extent_reports() {
    CANVAS_EXTENT_REPORTS.with(|values| values.borrow_mut().clear());
}

/// Take dimensions of resident compositor canvas allocations.
pub fn take_canvas_extent_reports() -> Vec<(u32, u32)> {
    CANVAS_EXTENT_REPORTS.with(|values| std::mem::take(&mut *values.borrow_mut()))
}

pub fn composite_images(
    backdrop: &Image,
    source: &Image,
    mode: &str,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    if backdrop.width != source.width
        || backdrop.height != source.height
        || !backdrop.role.is_color()
        || !source.role.is_color()
    {
        return Err(fail("composite input metadata is incompatible"));
    }
    let mut canvas = GpuCanvas::from_image(backdrop, depth, hdr)?;
    canvas.blend_image(source, mode, cancelled)?;
    canvas.finish()?.readback_image()
}

impl GpuCanvas {
    pub(crate) fn extent(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    pub fn new(width: u32, height: u32, time: Time, depth: u8, hdr: bool) -> Result<Self> {
        CANVAS_EXTENT_REPORTS.with(|values| {
            let mut values = values.borrow_mut();
            if values.len() < 128 {
                values.push((width, height));
            }
        });
        let context = gpu_context::shared().map_err(fail)?;
        let device_limits = context.device.limits();
        if width == 0
            || height == 0
            || !matches!(depth, 8 | 16 | 32)
            || (width as u64)
                .checked_mul(height as u64)
                .and_then(|size| size.checked_mul(16))
                .is_none_or(|size| size > MAX_IMAGE_BYTES)
            || width > device_limits.max_texture_dimension_2d
            || height > device_limits.max_texture_dimension_2d
        {
            return Err(fail("invalid canvas dimensions or precision"));
        }
        let current = Arc::new(create_frame_texture(
            &context,
            width,
            height,
            "2D compositor canvas",
        ));
        let alternate = Arc::new(create_frame_texture(
            &context,
            width,
            height,
            "2D compositor ping-pong",
        ));
        // wgpu-core lazily zero-initializes this uninitialized texture at the
        // first read. Avoid allocating and uploading a full CPU RGBA32F frame.
        #[cfg(test)]
        CANVAS_ZERO_UPLOAD_BYTES_AVOIDED.with(|value| {
            value.set(
                value
                    .get()
                    .saturating_add(u64::from(width) * u64::from(height) * 16),
            );
        });
        Ok(Self {
            context,
            current,
            alternate,
            width,
            height,
            time: time.validated().map_err(fail)?,
            depth,
            hdr,
            layers: 0,
        })
    }

    pub fn from_image(image: &Image, depth: u8, hdr: bool) -> Result<Self> {
        let frame = GpuFrame::upload_image(image, depth, hdr)?;
        let context = frame.context();
        let alternate = Arc::new(create_frame_texture(
            &context,
            image.width,
            image.height,
            "2D compositor ping-pong",
        ));
        Ok(Self {
            context,
            current: frame.texture_arc(),
            alternate,
            width: image.width,
            height: image.height,
            time: image.time,
            depth,
            hdr,
            layers: 0,
        })
    }

    pub(crate) fn from_resident_frame(frame: GpuFrame) -> Self {
        let context = frame.context();
        let alternate = Arc::new(create_frame_texture(
            &context,
            frame.width(),
            frame.height(),
            "Adjustment backdrop",
        ));
        Self {
            context,
            current: frame.texture_arc(),
            alternate,
            width: frame.width(),
            height: frame.height(),
            time: frame.time(),
            depth: frame.depth(),
            hdr: frame.hdr(),
            layers: 0,
        }
    }

    pub fn blend_image(
        &mut self,
        image: &Image,
        mode: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        let frame = GpuFrame::upload_image(image, self.depth, self.hdr)?;
        self.blend_frame(&frame, mode, cancelled)
    }

    pub fn blend_frame(
        &mut self,
        image: &GpuFrame,
        mode: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        if image.width() != self.width || image.height() != self.height || !image.role().is_color()
        {
            return Err(fail(format!(
                "layer frame metadata does not match canvas: frame={}x{} {:?}, canvas={}x{}",
                image.width(),
                image.height(),
                image.role(),
                self.width,
                self.height,
            )));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled",
            ));
        }
        let mode = blend_mode(mode)?;
        let pipeline = pipeline(&self.context)?;
        let is_current = self.layers.is_multiple_of(2);
        let (backdrop, output) = if is_current {
            (&self.current, &self.alternate)
        } else {
            (&self.alternate, &self.current)
        };
        let uniform = [self.width, self.height, self.depth as u32, mode]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let uniform_buffer =
            self.context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("2D compositor parameters"),
                    contents: &uniform,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
        let source_view = image.texture().create_view(&Default::default());
        let backdrop_view = backdrop.create_view(&Default::default());
        let output_view = output.create_view(&Default::default());
        let bind_group = self
            .context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("2D compositor"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&backdrop_view),
                    },
                ],
            });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("2D compositor layer blend"),
                });
        let timestamp_token = self
            .context
            .compute_pass_timestamp_writes("compositor/layer-blend");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("2D compositor layer blend"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled",
            ));
        }
        self.context.queue.submit([encoder.finish()]);
        self.layers += 1;
        Ok(())
    }

    /// Apply a validated resident chain and, for an exact terminal fusion
    /// operation, blend directly into the inactive canvas target.
    /// The chain dispatcher validates the whole chain before submission and
    /// completes its validation error scope before this method commits parity.
    pub(crate) fn apply_effect_chain(
        &mut self,
        image: &GpuFrame,
        effects: &[crate::document::Effect],
        blend: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<crate::gpu_effects::GpuEffectReport> {
        self.apply_effect_chain_inner(image, effects, blend, cancelled, false)?
            .ok_or_else(|| fail("ordinary effect chain unexpectedly refused its canvas route"))
    }

    pub(crate) fn apply_shipped_wave_terminal_chain(
        &mut self,
        image: &GpuFrame,
        effects: &[crate::document::Effect],
        blend: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<crate::gpu_effects::GpuEffectReport>> {
        self.apply_effect_chain_inner(image, effects, blend, cancelled, true)
    }

    fn apply_effect_chain_inner(
        &mut self,
        image: &GpuFrame,
        effects: &[crate::document::Effect],
        blend: &str,
        cancelled: &dyn Fn() -> bool,
        require_wave_terminal: bool,
    ) -> Result<Option<crate::gpu_effects::GpuEffectReport>> {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled before effect resolution",
            ));
        }
        if image.width() != self.width
            || image.height() != self.height
            || image.depth() != self.depth
            || image.hdr() != self.hdr
            || !Arc::ptr_eq(&self.context, &image.context())
        {
            return Err(fail(
                "terminal effect input does not match canvas context, extent, or precision",
            ));
        }
        let mode = match blend_mode(blend) {
            Ok(mode @ (0..=2 | 4)) => mode,
            _ if require_wave_terminal => return Ok(None),
            _ => {
                let (output, report) = crate::gpu_effects::apply_chain_frame(
                    image,
                    effects,
                    self.hdr,
                    u32::from(self.depth),
                    cancelled,
                )?;
                self.blend_frame(&output, blend, cancelled)?;
                return Ok(Some(report));
            }
        };
        let next_layer_count = self
            .layers
            .checked_add(1)
            .ok_or_else(|| fail("canvas layer count overflow"))?;
        let current_is_backdrop = self.layers.is_multiple_of(2);
        let (backdrop, output) = if current_is_backdrop {
            (&self.current, &self.alternate)
        } else {
            (&self.alternate, &self.current)
        };
        let valid_canvas_texture = |texture: &wgpu::Texture, usage: wgpu::TextureUsages| {
            texture.width() == self.width
                && texture.height() == self.height
                && texture.depth_or_array_layers() == 1
                && texture.dimension() == wgpu::TextureDimension::D2
                && texture.mip_level_count() == 1
                && texture.sample_count() == 1
                && texture.format() == wgpu::TextureFormat::Rgba32Float
                && texture.usage().contains(usage)
        };
        let image_texture = image.texture_arc();
        if !valid_canvas_texture(backdrop, wgpu::TextureUsages::TEXTURE_BINDING)
            || !valid_canvas_texture(output, wgpu::TextureUsages::STORAGE_BINDING)
            || Arc::ptr_eq(backdrop, output)
            || Arc::ptr_eq(backdrop, &image_texture)
            || Arc::ptr_eq(output, &image_texture)
        {
            return Err(fail(
                "terminal canvas textures have incompatible extent, format, usage, or aliasing",
            ));
        }
        let chain = crate::gpu_effects::resolve_validated_effect_chain(
            image,
            effects,
            self.hdr,
            u32::from(self.depth),
            cancelled,
            false,
        )?;
        if require_wave_terminal
            && !crate::gpu_effects::validated_chain_is_terminal_wave(&chain, mode)
        {
            return Ok(None);
        }
        let target = crate::gpu_effects::TerminalBlendTarget {
            context: self.context.clone(),
            backdrop: backdrop.clone(),
            output: output.clone(),
            width: self.width,
            height: self.height,
            blend_mode: mode,
        };
        let (frame, mut report) = crate::gpu_effects::dispatch_resolved_effect_chain_terminal(
            image, chain, &target, cancelled,
        )?;
        if let Some(frame) = frame {
            self.blend_frame(&frame, blend, cancelled)?;
        } else {
            self.layers = next_layer_count;
            report.terminal_blend_committed = true;
            crate::gpu_effects::record_terminal_canvas_commit(&report);
        }
        crate::gpu_effects::record_report(&report);
        Ok(Some(report))
    }

    /// Affine-sample a source, apply the source-stage precision boundary, and
    /// blend it into this canvas in one compute dispatch. This is valid only
    /// when no effect, mask, matte, or other stage must observe the separate
    /// transformed source frame.
    pub fn blend_affine_frame(
        &mut self,
        image: &GpuFrame,
        inverse: [f64; 6],
        local_size: [f64; 2],
        opacity: f64,
        mode: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        self.blend_affine_frame_at(image,inverse,local_size,opacity,mode,None,cancelled)
    }
    pub(crate) fn blend_affine_frame_at(
        &mut self,image:&GpuFrame,inverse:[f64;6],local_size:[f64;2],opacity:f64,mode:&str,
        region:Option<crate::region_render::RegionRect>,cancelled:&dyn Fn()->bool
    )->Result<()>{
        if region.is_some_and(|r|r.extent()!=[self.width,self.height]){
            return Err(fail("affine region output extent mismatch"));
        }
        let image_context = image.context();
        if !Arc::ptr_eq(&self.context, &image_context)
            || !image.role().is_color()
            || image.width() == 0
            || image.height() == 0
            || inverse
                .iter()
                .any(|value| !value.is_finite() || value.abs() > f32::MAX as f64)
            || local_size
                .iter()
                .any(|value| !value.is_finite() || *value <= 0.0 || *value > f32::MAX as f64)
            || !opacity.is_finite()
            || !(0.0..=1.0).contains(&opacity)
        {
            return Err(fail("invalid affine source blend metadata"));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled",
            ));
        }
        let mode = blend_mode(mode)?;
        let pipeline = source_blend_pipeline(&self.context,region.is_some())?;
        let is_current = self.layers.is_multiple_of(2);
        let (backdrop, output) = if is_current {
            (&self.current, &self.alternate)
        } else {
            (&self.alternate, &self.current)
        };
        let mut uniform = Vec::with_capacity(80);
        for value in [
            self.width,
            self.height,
            self.depth as u32,
            mode,
            image.width(),
            image.height(),
            region.map_or(0,|r|r.pixels()[0]),
            region.map_or(0,|r|r.pixels()[1]),
        ] {
            uniform.extend_from_slice(&value.to_le_bytes());
        }
        for value in [
            inverse[0], inverse[2], inverse[4], 0.0, inverse[1], inverse[3], inverse[5], 0.0,
        ] {
            uniform.extend_from_slice(&(value as f32).to_le_bytes());
        }
        for value in [local_size[0], local_size[1], opacity, 0.0] {
            uniform.extend_from_slice(&(value as f32).to_le_bytes());
        }
        let mut reservation = self
            .context
            .reserve_transient(uniform.len() as u64, "affine source blend uniform")?;
        let uniform_buffer =
            self.context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("GPU affine source plus blend parameters"),
                    contents: &uniform,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
        let source_view = image.texture().create_view(&Default::default());
        let output_view = output.create_view(&Default::default());
        let backdrop_view = backdrop.create_view(&Default::default());
        let bind_group = self
            .context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("GPU affine source plus blend"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&backdrop_view),
                    },
                ],
            });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("GPU affine source plus blend"),
                });
        let timestamp_token = self
            .context
            .compute_pass_timestamp_writes("compositor/affine-source-blend");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("GPU affine source plus blend"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-compositor",
                "render canceled",
            ));
        }
        let submission = self.context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        record_source_layer_extent(self.width, self.height);
        if region.is_some(){crate::profile_capture::count("Region affine 2D overlay workgroups",u64::from(self.width.div_ceil(8))*u64::from(self.height.div_ceil(8)));}
        self.layers += 1;
        Ok(())
    }

    pub fn finish(self) -> Result<GpuFrame> {
        let texture = if self.layers.is_multiple_of(2) {
            self.current
        } else {
            self.alternate
        };
        GpuFrame::from_texture(
            self.context,
            texture,
            self.width,
            self.height,
            self.time,
            ImageRole::Color,
            self.depth,
            self.hdr,
        )
    }

    /// Borrow the canvas's current composited pixels as a resident frame for
    /// an immediately submitted scene pass. The scene read is queued before
    /// any later canvas blend can overwrite either ping-pong texture; callers
    /// must not cache or defer this view beyond that ordered submission.
    pub(crate) fn snapshot_for_scene(&self) -> Result<GpuFrame> {
        let texture = if self.layers.is_multiple_of(2) {
            self.current.clone()
        } else {
            self.alternate.clone()
        };
        GpuFrame::from_texture(
            self.context.clone(),
            texture,
            self.width,
            self.height,
            self.time,
            ImageRole::Color,
            self.depth,
            self.hdr,
        )
    }
}

fn blend_mode(mode: &str) -> Result<u32> {
    match mode {
        "normal" => Ok(0),
        "multiply" => Ok(1),
        "screen" => Ok(2),
        "overlay" => Ok(3),
        "add" => Ok(4),
        "subtract" => Ok(5),
        "difference" => Ok(6),
        "darken" => Ok(7),
        "lighten" => Ok(8),
        "soft-light" => Ok(6500),
        "hard-light" => Ok(6501),
        "color-dodge" => Ok(6502),
        "color-burn" => Ok(6503),
        "exclusion" => Ok(6504),
        _ => Err(error(
            "INVALID_VALUE",
            "gpu-compositor.blend",
            "unsupported blend mode",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_color_source_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(SOLID_COLOR_WGSL)
            .unwrap_or_else(|failure| panic!("solid-color WGSL parse failed: {failure}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|failure| panic!("solid-color WGSL validation failed: {failure:#?}"));
    }

    #[test]
    fn source_layer_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(SOURCE_LAYER_WGSL)
            .unwrap_or_else(|failure| panic!("source-layer WGSL parse failed: {failure}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|failure| panic!("source-layer WGSL validation failed: {failure:#?}"));
    }

    #[test]
    #[ignore = "requires a native GPU; verifies only the trusted 1x1 solid source can extend to its shape-mask fringe"]
    fn native_reduced_solid_shape_fringe_samples_constant_outside_local_bounds() {
        let time = Time::new(1, 24).unwrap();
        let source =
            solid_color_source_frame([0.8, 0.2, 0.1, 1.0], 1.0, time, 32, false, &|| false)
                .unwrap();
        let authored = [17, 11];
        let target = [5, 3];
        let never_cancel = || false;
        let params = || SourceLayerRenderParams {
            width: 5,
            height: 3,
            inverse: [1.0, 0.0, 0.0, 1.0, -2.5, -2.5],
            local_size: [3.0, 3.0],
            opacity: 1.0,
            time,
            depth: 32,
            hdr: false,
            cancelled: &never_cancel,
        };
        let ordinary = render_source_layer_frame_on_target(&source, authored, target, params())
            .unwrap()
            .readback_image()
            .unwrap();
        let fringe =
            render_solid_shape_source_layer_frame_on_target(&source, authored, target, params())
                .unwrap()
                .readback_image()
                .unwrap();
        let ordinary_pixel = ordinary.pixels[0];
        let fringe_pixel = fringe.pixels[0];
        assert_eq!(ordinary_pixel, [0.0; 4]);
        assert_eq!(fringe_pixel, [0.8, 0.2, 0.1, 1.0]);

        let source_pixels = Image {
            role: ImageRole::Color,
            width: 2,
            height: 1,
            time,
            pixels: vec![[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]],
        };
        let raster = GpuFrame::upload_image(&source_pixels, 32, false).unwrap();
        let raster_image = render_source_layer_frame_on_target(
            &raster,
            authored,
            target,
            SourceLayerRenderParams {
                inverse: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                ..params()
            },
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(raster_image.pixels[0], [0.0, 1.0, 0.0, 1.0]);
        let outside_raster_pixel = raster_image.pixels[1];
        assert_eq!(outside_raster_pixel, [0.0; 4]);
        let rejected = match render_solid_shape_source_layer_frame_on_target(
            &raster,
            authored,
            target,
            params(),
        ) {
            Err(error) => error,
            Ok(_) => panic!("nonconstant raster source was accepted as a solid shape"),
        };
        assert!(rejected.to_string().contains("trusted 1×1 source"));
    }

    #[test]
    fn affine_source_blend_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(SOURCE_BLEND_WGSL)
            .unwrap_or_else(|failure| panic!("affine-source-blend WGSL parse failed: {failure}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|failure| {
            panic!("affine-source-blend WGSL validation failed: {failure:#?}")
        });
    }

    // Independently hand-calculated expected premultiplied overlap and alpha.
    // First pixel uses ordinary partial alpha; second exercises HDR/negative
    // nonoverlap preservation; remaining pixels test transparent endpoints.
    fn expanded_blend_oracles() -> Vec<(&'static str, [[f32;4];2])> {
        vec![
            ("soft-light", [[0.3,0.40625,0.2,0.7],[1.2,0.1,0.1,0.7]]),
            ("hard-light", [[0.35,0.35,0.4,0.7],[1.2,0.05,0.1,0.7]]),
            ("color-dodge",[[0.425,0.475,0.2,0.7],[1.2,0.15,0.1,0.7]]),
            ("color-burn", [[0.225,0.275,0.2,0.7],[1.2,0.05,0.1,0.7]]),
            ("exclusion", [[0.35,0.4,0.4,0.7],[1.0,0.15,0.2,0.7]]),
        ]
    }

    #[test]
    fn expanded_blend_cpu_reference_known_vectors() {
        let backdrop=[[0.125,0.375,0.,0.5],[1.,0.25,0.,0.5]];
        let source=[[0.3,0.1,0.4,0.4],[0.8,-0.2,0.2,0.4]];
        for (mode,expected) in expanded_blend_oracles() {
            for i in 0..2 {
                let mut actual=backdrop[i];
                crate::render::blend_pixel(&mut actual,source[i],mode);
                for c in 0..4 { assert!((actual[c]-expected[i][c]).abs()<2e-6,"{mode} {actual:?} {expected:?}"); }
            }
            let mut empty=[0.;4];
            crate::render::blend_pixel(&mut empty,source[0],mode);
            assert_eq!(empty,source[0]);
            let mut transparent=backdrop[0];
            crate::render::blend_pixel(&mut transparent,[0.;4],mode);
            assert_eq!(transparent,backdrop[0]);
        }
    }

    #[test]
    #[ignore = "requires native GPU; all three blend shader paths"]
    fn native_expanded_blends_match_independent_hdr_alpha_oracles() {
        let time=Time::new(0,1).unwrap();
        let image=|pixels| Image { role: ImageRole::Color,width:4,height:1,time,pixels };
        let backdrop=image(vec![[0.125,0.375,0.,0.5],[1.,0.25,0.,0.5],[0.;4],[0.125,0.375,0.,0.5]]);
        let source=image(vec![[0.3,0.1,0.4,0.4],[0.8,-0.2,0.2,0.4],[0.3,0.1,0.4,0.4],[0.;4]]);
        let bg=GpuFrame::upload_image(&backdrop,32,true).unwrap();
        let fg=GpuFrame::upload_image(&source,32,true).unwrap();
        for (mode,expected) in expanded_blend_oracles() {
            let expected=[expected[0],expected[1],source.pixels[2],backdrop.pixels[3]];
            let validate=|frame:GpuFrame| {
                let actual=frame.readback_image().unwrap();
                for (i,p) in actual.pixels.iter().enumerate() {
                    for c in 0..4 { assert!((p[c]-expected[i][c]).abs()<2e-5,"{mode} pixel {i}: {p:?} vs {:?}",expected[i]); }
                }
            };
            validate(crate::gpu_graph_ops::composite(&bg,&fg,mode,32,true,&||false).unwrap());
            let mut canvas=GpuCanvas::new(4,1,time,32,true).unwrap();
            canvas.blend_frame(&bg,"normal",&||false).unwrap();
            canvas.blend_frame(&fg,mode,&||false).unwrap();
            validate(canvas.finish().unwrap());
            let mut canvas=GpuCanvas::new(4,1,time,32,true).unwrap();
            canvas.blend_frame(&bg,"normal",&||false).unwrap();
            canvas.blend_affine_frame(&fg,[1.,0.,0.,1.,0.,0.],[4.,1.],1.,mode,&||false).unwrap();
            validate(canvas.finish().unwrap());
        }
    }

    #[test]
    #[ignore = "requires a native GPU; checks fused affine and blend stages against an independent scalar oracle"]
    fn native_affine_source_blend_matches_scalar_quantization_oracle() {
        let time = Time::new(7, 24).unwrap();
        let width = 5;
        let height = 3;
        let inverse = [0.8, 0.6, -0.6, 0.8, -1.1, 0.2];
        let local_size = [3.4, 2.2];
        let opacity = 0.63;
        let modes = ["normal", "screen", "multiply"];
        for depth in [8, 16, 32] {
            let backdrop_pixels = (0..width * height)
                .map(|index| {
                    let x = (index % width) as f32;
                    let y = (index / width) as f32;
                    let alpha = 0.35 + 0.05 * ((index % 5) as f32);
                    [
                        (0.12 + 0.03 * x) * alpha,
                        (0.08 + 0.025 * y) * alpha,
                        (0.04 + 0.01 * x) * alpha,
                        alpha,
                    ]
                })
                .collect::<Vec<_>>();
            let backdrop = Image {
                role: ImageRole::Color,
                width,
                height,
                time,
                pixels: backdrop_pixels.clone(),
            };
            let source_pixels = vec![
                [0.12, 0.04, 0.02, 0.25],
                [0.15, 0.08, 0.03, 0.30],
                [0.18, 0.06, 0.09, 0.36],
                [0.05, 0.14, 0.04, 0.28],
                [0.11, 0.12, 0.02, 0.32],
                [0.09, 0.05, 0.17, 0.34],
            ];
            let source = Image {
                role: ImageRole::Color,
                width: 3,
                height: 2,
                time,
                pixels: source_pixels.clone(),
            };
            let source_frame = GpuFrame::upload_image(&source, depth, false).unwrap();
            for mode in modes {
                let mut canvas = GpuCanvas::new(width, height, time, depth, false).unwrap();
                let backdrop_frame = GpuFrame::upload_image(&backdrop, depth, false).unwrap();
                canvas
                    .blend_frame(&backdrop_frame, "normal", &|| false)
                    .unwrap();
                canvas
                    .blend_affine_frame(&source_frame, inverse, local_size, opacity, mode, &|| {
                        false
                    })
                    .unwrap();
                let actual = canvas.finish().unwrap().readback_image().unwrap();
                let expected_backdrop = backdrop_pixels
                    .iter()
                    .copied()
                    .map(|pixel| scalar_quantize(pixel, depth))
                    .collect::<Vec<_>>();
                for y in 0..height {
                    for x in 0..width {
                        let pixel_index = (y * width + x) as usize;
                        let screen = [x as f32 + 0.5, y as f32 + 0.5];
                        let local = [
                            (inverse[0] as f32) * screen[0]
                                + (inverse[2] as f32) * screen[1]
                                + inverse[4] as f32,
                            (inverse[1] as f32) * screen[0]
                                + (inverse[3] as f32) * screen[1]
                                + inverse[5] as f32,
                        ];
                        let source_pixel = if local[0] >= 0.0
                            && local[1] >= 0.0
                            && local[0] < local_size[0] as f32
                            && local[1] < local_size[1] as f32
                        {
                            let sx = ((local[0] / local_size[0] as f32) * 3.0).floor() as usize;
                            let sy = ((local[1] / local_size[1] as f32) * 2.0).floor() as usize;
                            source_pixels[sy.min(1) * 3 + sx.min(2)]
                                .map(|value| value * opacity as f32)
                        } else {
                            [0.0; 4]
                        };
                        let source_pixel = scalar_quantize(source_pixel, depth);
                        let expected = scalar_quantize(
                            scalar_blend(expected_backdrop[pixel_index], source_pixel, mode),
                            depth,
                        );
                        for channel in 0..4 {
                            assert!(
                                (actual.pixels[pixel_index][channel] - expected[channel]).abs()
                                    <= 3.0e-5,
                                "depth {depth}, mode {mode}, pixel [{x},{y}], channel {channel}: GPU {:?}, expected {:?}",
                                actual.pixels[pixel_index],
                                expected
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; verifies empty canvas lazy-zero and first-blend semantics"]
    fn native_canvas_empty_and_first_blend_match_independent_oracle() {
        let time = Time::new(0, 1).unwrap();
        let _context = gpu_context::shared().expect("host GPU");
        for (width, height) in [(1, 1), (3, 5), (1920, 1080)] {
            for (depth, hdr) in [(8, false), (16, false), (32, false), (32, true)] {
                reset_canvas_zero_upload_bytes_avoided();
                let empty = GpuCanvas::new(width, height, time, depth, hdr)
                    .unwrap()
                    .finish()
                    .unwrap()
                    .readback_image()
                    .unwrap();
                assert_eq!(
                    take_canvas_zero_upload_bytes_avoided(),
                    u64::from(width) * u64::from(height) * 16
                );
                assert!(
                    empty.pixels.iter().all(|p| *p == [0.0; 4]),
                    "empty canvas {width}x{height} depth={depth} hdr={hdr}"
                );

                reset_canvas_zero_upload_bytes_avoided();
                let mut cancelled_canvas = GpuCanvas::new(width, height, time, depth, hdr).unwrap();
                let source =
                    solid_color_source_frame([0.4, 0.2, 0.8, 0.75], 0.6, time, depth, hdr, &|| {
                        false
                    })
                    .unwrap();
                assert!(cancelled_canvas
                    .blend_affine_frame(
                        &source,
                        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                        [f64::from(width), f64::from(height)],
                        1.0,
                        "normal",
                        &|| true
                    )
                    .is_err());
                assert_eq!(
                    take_canvas_zero_upload_bytes_avoided(),
                    u64::from(width) * u64::from(height) * 16
                );
                let after_cancel = cancelled_canvas.finish().unwrap().readback_image().unwrap();
                assert!(
                    after_cancel.pixels.iter().all(|p| *p == [0.0; 4]),
                    "cancelled first blend changed the empty canvas"
                );

                reset_canvas_zero_upload_bytes_avoided();
                let mut canvas = GpuCanvas::new(width, height, time, depth, hdr).unwrap();
                canvas
                    .blend_affine_frame(
                        &source,
                        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                        [f64::from(width), f64::from(height)],
                        1.0,
                        "normal",
                        &|| false,
                    )
                    .unwrap();
                assert_eq!(
                    take_canvas_zero_upload_bytes_avoided(),
                    u64::from(width) * u64::from(height) * 16
                );
                let actual = canvas.finish().unwrap().readback_image().unwrap();
                let expected_source = scalar_quantize(
                    [
                        0.4 * 0.75 * 0.6,
                        0.2 * 0.75 * 0.6,
                        0.8 * 0.75 * 0.6,
                        0.75 * 0.6,
                    ],
                    depth,
                );
                let expected =
                    scalar_quantize(scalar_blend([0.0; 4], expected_source, "normal"), depth);
                let indices = if width < 8 {
                    (0..actual.pixels.len()).collect::<Vec<_>>()
                } else {
                    vec![
                        0,
                        width as usize - 1,
                        (height as usize - 1) * width as usize,
                        actual.pixels.len() - 1,
                    ]
                };
                for index in indices {
                    for channel in 0..4 {
                        assert!(
                            (actual.pixels[index][channel] - expected[channel]).abs() <= 3.0e-5,
                            "first blend {width}x{height} depth={depth} hdr={hdr} pixel={index} channel={channel}: {:?} != {:?}",
                            actual.pixels[index],
                            expected
                        );
                    }
                }
            }
        }
    }

    fn scalar_quantize(value: [f32; 4], depth: u8) -> [f32; 4] {
        if depth == 32 {
            return value;
        }
        let levels = if depth == 8 { 255.0 } else { 65535.0 };
        let old_alpha = value[3].clamp(0.0, 1.0);
        let alpha = (old_alpha * levels + 0.5).floor() / levels;
        let mut output = [0.0; 4];
        output[3] = alpha;
        for channel in 0..3 {
            let straight = if old_alpha > 0.0 {
                value[channel] / old_alpha
            } else {
                0.0
            };
            output[channel] = (straight.clamp(0.0, 1.0) * levels + 0.5).floor() / levels * alpha;
        }
        output
    }

    fn scalar_blend(dst: [f32; 4], src: [f32; 4], mode: &str) -> [f32; 4] {
        let source_alpha = src[3];
        let backdrop_alpha = dst[3];
        if mode == "normal" {
            return std::array::from_fn(|channel| {
                src[channel] + dst[channel] * (1.0 - source_alpha)
            });
        }
        let mut output = [0.0; 4];
        output[3] = source_alpha + backdrop_alpha * (1.0 - source_alpha);
        for channel in 0..3 {
            let source = if source_alpha > 0.0 {
                src[channel] / source_alpha
            } else {
                0.0
            };
            let backdrop = if backdrop_alpha > 0.0 {
                dst[channel] / backdrop_alpha
            } else {
                0.0
            };
            let mixed = match mode {
                "multiply" => source * backdrop,
                "screen" => source + backdrop - source * backdrop,
                _ => unreachable!(),
            };
            output[channel] = src[channel] * (1.0 - backdrop_alpha)
                + dst[channel] * (1.0 - source_alpha)
                + source_alpha * backdrop_alpha * mixed;
        }
        output
    }

    #[test]
    fn solid_color_source_rejects_invalid_metadata_and_pre_cancel() {
        let time = Time::new(1, 24).unwrap();
        for (color, opacity, depth) in [
            ([0.2, 0.3, 0.4, 1.0], 1.0, 24),
            ([0.2, 0.3, 0.4, 1.01], 1.0, 32),
            ([0.2, 0.3, 0.4, 1.0], f64::NAN, 32),
            ([f64::MAX, 0.3, 0.4, 1.0], 1.0, 32),
        ] {
            let Err(invalid) =
                solid_color_source_frame(color, opacity, time, depth, false, &|| false)
            else {
                panic!("invalid solid source input was accepted")
            };
            assert_eq!(invalid.code, "INVALID_VALUE");
        }

        let Err(cancelled) =
            solid_color_source_frame([0.2, 0.3, 0.4, 1.0], 1.0, time, 32, false, &|| true)
        else {
            panic!("pre-cancelled solid source was accepted")
        };
        assert_eq!(cancelled.code, "RENDER_SUPERSEDED");
    }

    #[test]
    #[ignore = "requires a native GPU; checks HDR solid-color generation and opacity on the device"]
    fn native_solid_color_source_preserves_hdr_and_metadata() {
        let time = Time::new(7, 24).unwrap();
        let frame = solid_color_source_frame([1.5, 0.5, 2.0, 0.4], 0.25, time, 32, true, &|| false)
            .unwrap();
        assert_eq!((frame.width(), frame.height(), frame.time()), (1, 1, time));
        assert_eq!((frame.depth(), frame.hdr()), (32, true));
        let pixel = frame.readback_image().unwrap().pixels[0];
        let expected = [0.15f32, 0.05, 0.2, 0.1];
        for channel in 0..4 {
            assert!(
                (pixel[channel] - expected[channel]).abs() <= 1.0e-7,
                "HDR constant source channel {channel}: {:?} != {:?}",
                pixel,
                expected
            );
        }
        let transparent =
            solid_color_source_frame([2.0, 1.0, 0.5, 0.0], 0.75, time, 32, true, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        assert_eq!(transparent, [0.0; 4]);
    }

    #[test]
    fn roto_matte_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(ROTO_MATTE_WGSL)
            .unwrap_or_else(|error| panic!("Roto matte WGSL parse failed: {error}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("Roto matte WGSL validation failed: {error:#?}"));
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn roto_matte_applies_transformed_bilinear_coverage_on_gpu() {
        let time = Time::new(3, 24).unwrap();
        let source = Image {
            role: ImageRole::Color,
            width: 3,
            height: 2,
            time,
            pixels: vec![
                [0.2, 0.1, 0.0, 0.4],
                [0.2, 0.0, 0.1, 0.3],
                [0.1, 0.2, 0.3, 0.6],
                [0.0, 0.3, 0.1, 0.5],
                [0.3, 0.2, 0.1, 0.7],
                [0.1, 0.2, 0.2, 0.5],
            ],
        };
        let matte = crate::roto::Matte {
            width: 2,
            height: 2,
            alpha: vec![0.0, 0.25, 0.5, 1.0],
        };
        let amount = 0.65;
        let gpu = GpuFrame::upload_image(&source, 32, true).unwrap();
        let actual = apply_roto_matte(
            &gpu,
            &matte,
            crate::parenting::IDENTITY,
            [3.0, 2.0],
            amount,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (actual, source)) in actual.pixels.iter().zip(&source.pixels).enumerate() {
            let x = (index % 3) as f64;
            let y = (index / 3) as f64;
            let coverage = matte.sample([(x + 0.5) / 3.0, (y + 0.5) / 2.0]);
            let factor = (1.0 - amount + amount * coverage) as f32;
            for channel in 0..4 {
                let expected = source[channel] * factor;
                assert!(
                    (actual[channel] - expected).abs() < 1e-6,
                    "pixel {index}, channel {channel}: GPU {} != CPU {expected}",
                    actual[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn resident_source_affine_scale_rotation_and_opacity_match_cpu_sampling() {
        let time = Time::new(3, 24).unwrap();
        let source_image = Image {
            role: ImageRole::Color,
            width: 2,
            height: 2,
            time,
            pixels: vec![
                [0.2, 0.0, 0.0, 0.4],
                [0.0, 0.3, 0.0, 0.6],
                [0.0, 0.0, 0.4, 0.8],
                [0.1, 0.2, 0.3, 1.0],
            ],
        };
        let source = GpuFrame::upload_image(&source_image, 32, true).unwrap();
        let scaled = render_source_layer_frame(
            &source,
            SourceLayerRenderParams {
                width: 4,
                height: 4,
                inverse: [0.5, 0.0, 0.0, 0.5, 0.0, 0.0],
                local_size: [2.0, 2.0],
                opacity: 0.5,
                time,
                depth: 32,
                hdr: true,
                cancelled: &|| false,
            },
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for y in 0..4 {
            for x in 0..4 {
                let source_index = (y / 2) * 2 + (x / 2);
                let expected = source_image.pixels[source_index].map(|value| value * 0.5);
                let actual = scaled.pixels[y * 4 + x];
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() < 1e-6,
                        "scaled pixel ({x},{y}) channel {channel}: {} != {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
        }

        let rotated = render_source_layer_frame(
            &source,
            SourceLayerRenderParams {
                width: 2,
                height: 2,
                inverse: [0.0, -1.0, 1.0, 0.0, 0.0, 2.0],
                local_size: [2.0, 2.0],
                opacity: 1.0,
                time,
                depth: 32,
                hdr: true,
                cancelled: &|| false,
            },
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let expected = [
            source_image.pixels[2],
            source_image.pixels[0],
            source_image.pixels[3],
            source_image.pixels[1],
        ];
        assert_eq!(rotated.pixels, expected);
    }
}
