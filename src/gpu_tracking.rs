//! GPU grayscale pyramids and bounded patch-correlation scoring for point tracking.
//!
//! Image-wide luminance conversion, pyramid construction, and candidate-pixel
//! correlation run on the shared device. Only the bounded score grid is read
//! back so the CPU can preserve the existing stable candidate ordering,
//! ambiguity policy, and subpixel fit.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_frame::{create_frame_texture, GpuFrame},
    tracking_match::Match,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use wgpu::util::DeviceExt;

const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;
const MAX_SEARCH: usize = 96;
const MAX_RADIUS: usize = 32;

const GRAY_WGSL: &str = r#"
struct Params { width:u32, height:u32, _pad0:u32, _pad1:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var output:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn linear_to_srgb(v:f32)->f32 {
  let c=clamp(v,0.0,1.0);
  if c<=0.0031308 { return c*12.92; }
  return 1.055*pow(c,1.0/2.4)-0.055;
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
  if gid.x>=params.width||gid.y>=params.height{return;}
  let pixel=textureLoad(source,vec2<i32>(gid.xy),0);
  var rgb=vec3<f32>(0.0);
  if pixel.a>0.0 { rgb=pixel.rgb/pixel.a; }
  let gray=linear_to_srgb(rgb.r)*0.2126+linear_to_srgb(rgb.g)*0.7152+linear_to_srgb(rgb.b)*0.0722;
  textureStore(output,vec2<i32>(gid.xy),vec4<f32>(gray,0.0,0.0,1.0));
}
"#;

const RAW_GRAY_WGSL: &str = r#"
struct Params {
  source:vec4<u32>, // width, height, channels, bits per channel
  output:vec4<u32>, // width, height, transfer is sRGB, channel order is BGRA
  semantics:vec4<u32>, // premultiplied alpha, opaque alpha, reserved, reserved
}
@group(0) @binding(0) var<storage,read> source_bytes:array<u32>;
@group(0) @binding(1) var output:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var<storage,read_write> validation:atomic<u32>;

fn raw_component(sample_index:u32)->f32 {
  let bit_index=sample_index*params.source.w;
  let word=source_bytes[bit_index/32u];
  if params.source.w==8u { return f32((word>>((bit_index%32u)*1u))&255u)/255.0; }
  if params.source.w==16u { return f32((word>>(bit_index%32u))&65535u)/65535.0; }
  let value=bitcast<f32>(word);
  if (bitcast<u32>(value)&0x7f800000u)==0x7f800000u {
    atomicOr(&validation,1u);
    return 0.0;
  }
  return value;
}

fn straight_pixel(x:u32,y:u32)->vec3<f32> {
  let base=(y*params.source.x+x)*params.source.z;
  var red=raw_component(base);
  var green=red;
  var blue=red;
  if params.source.z>=3u {
    green=raw_component(base+1u);
    if params.output.w==1u {
      blue=raw_component(base);
      red=raw_component(base+2u);
    } else {
      blue=raw_component(base+2u);
    }
  }
  var alpha=1.0;
  if params.source.z==2u { alpha=raw_component(base+1u); }
  if params.source.z==4u { alpha=raw_component(base+3u); }
  alpha=clamp(alpha,0.0,1.0);
  if params.semantics.x!=0u {
    if params.source.w==8u {
      let alpha_byte=u32(round(clamp(alpha,0.0,1.0)*255.0));
      if alpha_byte>0u && alpha_byte<255u {
        let red_byte=u32(round(clamp(red,0.0,1.0)*255.0));
        let green_byte=u32(round(clamp(green,0.0,1.0)*255.0));
        let blue_byte=u32(round(clamp(blue,0.0,1.0)*255.0));
        red=f32(min((red_byte*255u+alpha_byte/2u)/alpha_byte,255u))/255.0;
        green=f32(min((green_byte*255u+alpha_byte/2u)/alpha_byte,255u))/255.0;
        blue=f32(min((blue_byte*255u+alpha_byte/2u)/alpha_byte,255u))/255.0;
      }
    } else if alpha>0.0 {
      red/=alpha; green/=alpha; blue/=alpha;
    }
  }
  return vec3<f32>(red,green,blue);
}

fn linear_to_srgb(value:f32)->f32 {
  let c=clamp(value,0.0,1.0);
  if c<=0.0031308 { return c*12.92; }
  return 1.055*pow(c,1.0/2.4)-0.055;
}

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
  if gid.x>=params.output.x||gid.y>=params.output.y{return;}
  let scale=vec2<f32>(params.source.xy)/vec2<f32>(params.output.xy);
  let start=vec2<f32>(gid.xy)*scale;
  let end=vec2<f32>(gid.xy+vec2<u32>(1u))*scale;
  let low=vec2<u32>(floor(start));
  let high=min(vec2<u32>(ceil(end)),params.source.xy);
  var rgb_sum=vec3<f32>(0.0);
  var total=0.0;
  for(var y=low.y;y<high.y;y=y+1u){
    let wy=max(0.0,min(end.y,f32(y+1u))-max(start.y,f32(y)));
    for(var x=low.x;x<high.x;x=x+1u){
      let wx=max(0.0,min(end.x,f32(x+1u))-max(start.x,f32(x)));
      let weight=wx*wy;
      rgb_sum+=straight_pixel(x,y)*weight;
      total+=weight;
    }
  }
  var rgb=rgb_sum/max(total,1e-20);
  if params.source.w>8u && params.output.z==0u {
    rgb=vec3<f32>(linear_to_srgb(rgb.r),linear_to_srgb(rgb.g),linear_to_srgb(rgb.b));
  }
  let quantized=round(clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0))*255.0)/255.0;
  let gray=quantized.r*0.2126+quantized.g*0.7152+quantized.b*0.0722;
  textureStore(output,vec2<i32>(gid.xy),vec4<f32>(gray,0.0,0.0,1.0));
}
"#;

const HALF_WGSL: &str = r#"
struct Params { source_width:u32, source_height:u32, width:u32, height:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var output:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
  if gid.x>=params.width||gid.y>=params.height{return;}
  let p=vec2<i32>(gid.xy)*2;
  let value=(textureLoad(source,p,0).r+textureLoad(source,p+vec2<i32>(1,0),0).r+
    textureLoad(source,p+vec2<i32>(0,1),0).r+textureLoad(source,p+vec2<i32>(1,1),0).r)*0.25;
  textureStore(output,vec2<i32>(gid.xy),vec4<f32>(value,0.0,0.0,1.0));
}
"#;

const SCORE_WGSL: &str = r#"
struct Params {
  images:vec4<u32>, // ref width/height, next width/height
  candidates:vec4<u32>, // output width/height, radius, patch sample count
  patch_data:vec4<f32>, // reference center, candidate search center
  bounds:vec4<f32>, // search radius in original coordinates, scale, candidate bound, reserved
}
@group(0) @binding(0) var reference:texture_2d<f32>;
@group(0) @binding(1) var current:texture_2d<f32>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var<storage,read_write> scores:array<vec2<f32>>;

fn sample_gray(use_reference:bool, dimensions:vec2<u32>, p:vec2<f32>)->f32 {
  if p.x<0.0||p.y<0.0||p.x>=f32(dimensions.x-1u)||p.y>=f32(dimensions.y-1u){return -3.0;}
  let base=vec2<i32>(floor(p));
  let fraction=fract(p);
  var a=0.0; var b=0.0; var c=0.0; var d=0.0;
  if use_reference {
    a=textureLoad(reference,base,0).r;
    b=textureLoad(reference,base+vec2<i32>(1,0),0).r;
    c=textureLoad(reference,base+vec2<i32>(0,1),0).r;
    d=textureLoad(reference,base+vec2<i32>(1,1),0).r;
  } else {
    a=textureLoad(current,base,0).r;
    b=textureLoad(current,base+vec2<i32>(1,0),0).r;
    c=textureLoad(current,base+vec2<i32>(0,1),0).r;
    d=textureLoad(current,base+vec2<i32>(1,1),0).r;
  }
  return mix(mix(a,b,fraction.x),mix(c,d,fraction.x),fraction.y);
}

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
  if gid.x>=params.candidates.x||gid.y>=params.candidates.y{return;}
  let radius=i32(params.candidates.z);
  let bound=params.bounds.z;
  let offset=vec2<f32>(gid.xy)-vec2<f32>(bound);
  let center=params.patch_data.zw+offset;
  let seed=params.patch_data.xy;
  let count=f32(params.candidates.w);
  var ref_sum=0.0;
  var ref_square=0.0;
  for(var y=-radius;y<=radius;y=y+1){
    for(var x=-radius;x<=radius;x=x+1){
      let value=sample_gray(true,params.images.xy,seed-vec2<f32>(0.5)+vec2<f32>(f32(x),f32(y)));
      if value< -2.0 { scores[gid.y*params.candidates.x+gid.x]=vec2<f32>(-2.0,0.0); return; }
      ref_sum+=value;
      ref_square+=value*value;
    }
  }
  let ref_norm=ref_square-ref_sum*ref_sum/count;
  let variance=ref_norm/count;
  if ref_norm<1e-9 { scores[gid.y*params.candidates.x+gid.x]=vec2<f32>(-2.0,variance); return; }
  var next_sum=0.0;
  var next_square=0.0;
  var dot=0.0;
  for(var y=-radius;y<=radius;y=y+1){
    for(var x=-radius;x<=radius;x=x+1){
      let reference_value=sample_gray(true,params.images.xy,seed-vec2<f32>(0.5)+vec2<f32>(f32(x),f32(y)));
      let current_value=sample_gray(false,params.images.zw,center-vec2<f32>(0.5)+vec2<f32>(f32(x),f32(y)));
      if current_value< -2.0 { scores[gid.y*params.candidates.x+gid.x]=vec2<f32>(-2.0,variance); return; }
      next_sum+=current_value;
      next_square+=current_value*current_value;
      dot+=reference_value*current_value;
    }
  }
  let next_norm=next_square-next_sum*next_sum/count;
  if next_norm<1e-9 { scores[gid.y*params.candidates.x+gid.x]=vec2<f32>(-2.0,variance); return; }
  let score=(dot-ref_sum*next_sum/count)/sqrt(next_norm*ref_norm);
  scores[gid.y*params.candidates.x+gid.x]=vec2<f32>(score,variance);
}
"#;

struct GpuLevel {
    texture: Arc<wgpu::Texture>,
    width: usize,
    height: usize,
}

pub struct Pyramid {
    context: Arc<GpuContext>,
    levels: Vec<GpuLevel>,
}

struct Runtime {
    context: Arc<GpuContext>,
    gray: wgpu::ComputePipeline,
    raw_gray: wgpu::ComputePipeline,
    half: wgpu::ComputePipeline,
    score: wgpu::ComputePipeline,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-tracking", &message.to_string())
}

fn runtime(context: &Arc<GpuContext>) -> Result<std::sync::MutexGuard<'_, Option<Runtime>>> {
    let runtime = RUNTIME.get_or_init(Default::default);
    let mut guard = runtime
        .lock()
        .map_err(|_| fail("GPU_TRACKING_ERROR", "runtime lock poisoned"))?;
    if guard
        .as_ref()
        .is_some_and(|installed| !Arc::ptr_eq(&installed.context, context))
    {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "tracking runtime uses another device",
        ));
    }
    if guard.is_none() {
        let _lock = context
            .pipeline_lock
            .lock()
            .map_err(|_| fail("GPU_TRACKING_ERROR", "shared pipeline lock poisoned"))?;
        let scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let make = |source: &str, label: &str| {
            let module = context
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });
            context
                .device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(label),
                    layout: None,
                    module: &module,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                })
        };
        let gray = make(GRAY_WGSL, "tracking grayscale");
        let raw_gray = make(RAW_GRAY_WGSL, "tracking raw-media grayscale and thumbnail");
        let half = make(HALF_WGSL, "tracking pyramid downsample");
        let score = make(SCORE_WGSL, "tracking ZNCC candidate scoring");
        if let Some(validation) = pollster::block_on(scope.pop()) {
            return Err(fail("GPU_SHADER_INVALID", validation));
        }
        *guard = Some(Runtime {
            context: context.clone(),
            gray,
            raw_gray,
            half,
            score,
        });
    }
    Ok(guard)
}

/// A grayscale pyramid whose full image data remains on the GPU.
impl Pyramid {
    pub fn from_frame(frame: &GpuFrame, max_levels: usize) -> Result<Self> {
        if !frame.role().is_color() || !(1..=3).contains(&max_levels) {
            return Err(fail(
                "INVALID_IMAGE",
                "tracking needs a color frame and 1-3 levels",
            ));
        }
        let context = frame.context();
        if (frame.width() as u64)
            .checked_mul(frame.height() as u64)
            .and_then(|pixels| pixels.checked_mul(16))
            .is_none_or(|bytes| bytes > MAX_FRAME_BYTES)
        {
            return Err(fail(
                "LIMIT_EXCEEDED",
                "tracking frame exceeds the GPU budget",
            ));
        }
        let mut guard = runtime(&context)?;
        let installed = guard.as_mut().unwrap();
        let width = frame.width() as usize;
        let height = frame.height() as usize;
        let first = Arc::new(create_frame_texture(
            &context,
            width as u32,
            height as u32,
            "tracking grayscale",
        ));
        let first_view = first.create_view(&Default::default());
        let input_view = frame.texture().create_view(&Default::default());
        let uniform = [width as u32, height as u32, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let uniform_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tracking grayscale parameters"),
                contents: &uniform,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tracking grayscale"),
                layout: &installed.gray.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&first_view),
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
                label: Some("tracking grayscale"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("tracking grayscale"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&installed.gray);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups((width as u32).div_ceil(8), (height as u32).div_ceil(8), 1);
        }
        context.queue.submit([encoder.finish()]);
        pyramid_from_first(
            context.clone(),
            first,
            width,
            height,
            max_levels,
            &installed.half,
        )
    }

    /// Build the analysis image directly from packed decoder bytes. Source
    /// channel interpretation and thumbnailing remain on the GPU, before
    /// grayscale and pyramid generation.
    pub fn from_decoded(
        decoded: &crate::gpu_media::DecodedRaster,
        target_width: u32,
        target_height: u32,
        max_levels: usize,
    ) -> Result<Self> {
        let expected_source_bytes = u64::from(decoded.width)
            .checked_mul(u64::from(decoded.height))
            .and_then(|pixels| pixels.checked_mul(u64::from(decoded.channels)))
            .and_then(|samples| samples.checked_mul(u64::from(decoded.sample_bits / 8)));
        if !matches!(max_levels, 1..=3)
            || decoded.width == 0
            || decoded.height == 0
            || target_width == 0
            || target_height == 0
            || !matches!(decoded.channels, 1..=4)
            || !matches!(decoded.sample_bits, 8 | 16 | 32)
            || expected_source_bytes != Some(decoded.bytes.len() as u64)
            || (decoded.channel_order == crate::gpu_media::ChannelOrder::Bgra
                && decoded.channels != 4)
            || (decoded.channel_order == crate::gpu_media::ChannelOrder::Bgr
                && decoded.channels != 3)
            || (decoded.alpha_mode == crate::gpu_media::AlphaMode::Premultiplied
                && !matches!(decoded.channels, 2 | 4))
        {
            return Err(fail(
                "INVALID_IMAGE",
                "invalid raw tracking source dimensions or format",
            ));
        }
        let context = gpu_context::shared().map_err(|failure| fail("GPU_UNAVAILABLE", failure))?;
        let source_bytes = decoded
            .bytes
            .len()
            .checked_add(3)
            .ok_or_else(|| fail("LIMIT_EXCEEDED", "source byte count overflow"))?
            & !3;
        if source_bytes == 0
            || source_bytes as u64 > context.device.limits().max_storage_buffer_binding_size
            || (target_width as u64)
                .checked_mul(target_height as u64)
                .and_then(|pixels| pixels.checked_mul(16))
                .is_none_or(|bytes| bytes > MAX_FRAME_BYTES)
            || target_width > context.device.limits().max_texture_dimension_2d
            || target_height > context.device.limits().max_texture_dimension_2d
        {
            return Err(fail(
                "LIMIT_EXCEEDED",
                "raw tracking source exceeds GPU limits",
            ));
        }
        let mut guard = runtime(&context)?;
        let installed = guard.as_mut().unwrap();
        let mut bytes = decoded.bytes.to_vec();
        bytes.resize(source_bytes, 0);
        let source = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("raw tracking source pixels"),
                contents: &bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output_texture = Arc::new(create_frame_texture(
            &context,
            target_width,
            target_height,
            "raw tracking grayscale",
        ));
        let output_view = output_texture.create_view(&Default::default());
        let validation = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("raw tracking source validation"),
                contents: &[0, 0, 0, 0],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            });
        let validation_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("raw tracking source validation readback"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let uniform = [
            decoded.width,
            decoded.height,
            decoded.channels,
            decoded.sample_bits,
            target_width,
            target_height,
            decoded.transfer_srgb as u32,
            matches!(
                decoded.channel_order,
                crate::gpu_media::ChannelOrder::Bgra | crate::gpu_media::ChannelOrder::Bgr
            ) as u32,
            (decoded.alpha_mode == crate::gpu_media::AlphaMode::Premultiplied) as u32,
            (decoded.alpha_mode == crate::gpu_media::AlphaMode::Opaque) as u32,
            0,
            0,
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
        let uniform_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("raw tracking conversion parameters"),
                contents: &uniform,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("raw tracking conversion"),
                layout: &installed.raw_gray.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: source.as_entire_binding(),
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
                        resource: validation.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("raw tracking conversion"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("raw tracking conversion"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&installed.raw_gray);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&validation, 0, &validation_staging, 0, 4);
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        validation_staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
        receiver
            .recv_timeout(Duration::from_secs(2))
            .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?
            .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
        let mapped = validation_staging
            .slice(..)
            .get_mapped_range()
            .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
        let invalid = u32::from_le_bytes(mapped[..4].try_into().unwrap()) != 0;
        drop(mapped);
        validation_staging.unmap();
        if invalid {
            return Err(fail(
                "INVALID_IMAGE",
                "tracking source contains nonfinite float samples",
            ));
        }
        pyramid_from_first(
            context.clone(),
            output_texture,
            target_width as usize,
            target_height as usize,
            max_levels,
            &installed.half,
        )
    }
}

fn pyramid_from_first(
    context: Arc<GpuContext>,
    first: Arc<wgpu::Texture>,
    width: usize,
    height: usize,
    max_levels: usize,
    half_pipeline: &wgpu::ComputePipeline,
) -> Result<Pyramid> {
    let mut levels = vec![GpuLevel {
        texture: first,
        width,
        height,
    }];
    for _ in 1..max_levels {
        let previous = levels.last().unwrap();
        if previous.width < 16 || previous.height < 16 {
            break;
        }
        let next_width = previous.width / 2;
        let next_height = previous.height / 2;
        let texture = Arc::new(create_frame_texture(
            &context,
            next_width as u32,
            next_height as u32,
            "tracking pyramid level",
        ));
        let previous_view = previous.texture.create_view(&Default::default());
        let output_view = texture.create_view(&Default::default());
        let uniform = [
            previous.width as u32,
            previous.height as u32,
            next_width as u32,
            next_height as u32,
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
        let uniform_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tracking pyramid parameters"),
                contents: &uniform,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tracking pyramid level"),
                layout: &half_pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&previous_view),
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
                label: Some("tracking pyramid level"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("tracking pyramid level"),
                timestamp_writes: None,
            });
            pass.set_pipeline(half_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                (next_width as u32).div_ceil(8),
                (next_height as u32).div_ceil(8),
                1,
            );
        }
        context.queue.submit([encoder.finish()]);
        levels.push(GpuLevel {
            texture,
            width: next_width,
            height: next_height,
        });
    }
    Ok(Pyramid { context, levels })
}

/// Track one patch through two GPU-resident pyramids with the existing bounds.
#[allow(clippy::too_many_arguments)]
pub fn track(
    reference: &Pyramid,
    next: &Pyramid,
    seed: [f64; 2],
    guess: [f64; 2],
    radius: usize,
    search: usize,
    min_score: f64,
    min_margin: f64,
) -> Result<Match> {
    let mut result = Match {
        position: guess,
        correlation: -1.,
        ambiguity: 0.,
        variance: 0.,
        valid: false,
        reason: "Invalid border or textureless feature".into(),
    };
    if !(3..=MAX_RADIUS).contains(&radius)
        || search < radius
        || search > MAX_SEARCH
        || reference.levels.is_empty()
        || next.levels.is_empty()
    {
        return Ok(result);
    }
    if !Arc::ptr_eq(&reference.context, &next.context) {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "tracking pyramids use different devices",
        ));
    }
    let level_count = reference
        .levels
        .len()
        .min(next.levels.len())
        .min(3)
        .min(if radius >= 12 {
            3
        } else if radius >= 6 {
            2
        } else {
            1
        });
    let mut best = guess;
    let mut ambiguity = 1.0;
    for level_index in (0..level_count).rev() {
        let scale = (1usize << level_index) as f64;
        let level_radius = (radius / (1 << level_index)).max(2);
        let level_seed = [seed[0] / scale, seed[1] / scale];
        let center = if level_index == 0 {
            guess
        } else {
            [best[0] / scale, best[1] / scale]
        };
        let bound = if level_index == level_count - 1 || level_index == 0 {
            (search as f64 / scale).ceil() as usize
        } else {
            3
        };
        let (scores, variance) = score_candidates(
            reference,
            next,
            level_index,
            level_seed,
            center,
            level_radius,
            bound,
            search as f64,
            scale,
        )?;
        if level_index == 0 {
            result.variance = variance;
        }
        if level_index == 0 && result.variance < 0.0001 {
            return Ok(result);
        }
        let width = 2 * bound + 1;
        let mut candidates = Vec::with_capacity(scores.len());
        for (index, score) in scores.into_iter().enumerate() {
            let x = index % width;
            let y = index / width;
            let position = [
                center[0] + x as f64 - bound as f64,
                center[1] + y as f64 - bound as f64,
            ];
            if (position[0] * scale - guess[0]).abs() > search as f64
                || (position[1] * scale - guess[1]).abs() > search as f64
            {
                continue;
            }
            candidates.push((score, position));
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(&(score, position)) = candidates.first() else {
            return Ok(result);
        };
        if level_index == 0 {
            let second = candidates
                .iter()
                .find(|(_, point)| {
                    (point[0] - position[0]).abs() > 2. || (point[1] - position[1]).abs() > 2.
                })
                .map_or(-1., |value| value.0);
            ambiguity = score - second;
        }
        best = [position[0] * scale, position[1] * scale];
        result.correlation = score;
        if level_index == 0 {
            for axis in 0..2 {
                let mut low = position;
                let mut high = position;
                low[axis] -= 1.;
                high[axis] += 1.;
                let low_score = score_candidates(
                    reference,
                    next,
                    0,
                    level_seed,
                    low,
                    level_radius,
                    0,
                    search as f64,
                    1.,
                )?
                .0[0];
                let high_score = score_candidates(
                    reference,
                    next,
                    0,
                    level_seed,
                    high,
                    level_radius,
                    0,
                    search as f64,
                    1.,
                )?
                .0[0];
                let denominator = low_score - 2. * score + high_score;
                if low_score > -1. && high_score > -1. && denominator < -1e-8 {
                    best[axis] +=
                        ((low_score - high_score) / (2. * denominator)).clamp(-0.75, 0.75);
                }
            }
        }
    }
    result.position = best;
    result.ambiguity = ambiguity;
    result.valid = result.correlation >= min_score
        && ambiguity >= min_margin
        && (best[0] - guess[0]).abs() < search as f64 - 0.75
        && (best[1] - guess[1]).abs() < search as f64 - 0.75;
    result.reason = if result.valid {
        "Measured"
    } else {
        "Low correlation, ambiguous match or search boundary"
    }
    .into();
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn score_candidates(
    reference: &Pyramid,
    next: &Pyramid,
    level_index: usize,
    seed: [f64; 2],
    center: [f64; 2],
    radius: usize,
    bound: usize,
    search: f64,
    scale: f64,
) -> Result<(Vec<f64>, f64)> {
    let context = &reference.context;
    let mut guard = runtime(context)?;
    let pipeline = &guard.as_mut().unwrap().score;
    let a = &reference.levels[level_index];
    let b = &next.levels[level_index];
    let output_width = bound
        .checked_mul(2)
        .and_then(|n| n.checked_add(1))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "candidate width overflow"))?;
    let output_height = output_width;
    let count = (radius * 2 + 1)
        .checked_pow(2)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "patch size overflow"))?;
    let size = output_width
        .checked_mul(output_height)
        .and_then(|n| n.checked_mul(8))
        .filter(|n| *n <= 4 * 1024 * 1024)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "candidate score grid too large"))?;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU tracking candidate scores"),
        size: size as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU tracking compact scores"),
        size: size as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let uniform = [
        a.width as u32,
        a.height as u32,
        b.width as u32,
        b.height as u32,
        output_width as u32,
        output_height as u32,
        radius as u32,
        count as u32,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let mut params = uniform;
    for value in [
        seed[0] as f32,
        seed[1] as f32,
        center[0] as f32,
        center[1] as f32,
        search as f32,
        scale as f32,
        bound as f32,
        0.0,
    ] {
        params.extend_from_slice(&value.to_le_bytes());
    }
    let uniform_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU tracking score parameters"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let a_view = a.texture.create_view(&Default::default());
    let b_view = b.texture.create_view(&Default::default());
    let group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU tracking candidate score grid"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&a_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&b_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: output.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU tracking candidate scoring"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU tracking candidate scoring"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(
            (output_width as u32).div_ceil(8),
            (output_height as u32).div_ceil(8),
            1,
        );
    }
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size as u64);
    let submission = context.queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?
        .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
    let mapped = staging
        .slice(..)
        .get_mapped_range()
        .map_err(|failure| fail("GPU_TRACKING_ERROR", failure))?;
    let values = mapped
        .chunks_exact(8)
        .map(|pair| {
            (
                f32::from_le_bytes(pair[0..4].try_into().unwrap()) as f64,
                f32::from_le_bytes(pair[4..8].try_into().unwrap()) as f64,
            )
        })
        .collect::<Vec<_>>();
    drop(mapped);
    staging.unmap();
    let variance = values.first().map_or(0., |value| value.1);
    Ok((values.into_iter().map(|value| value.0).collect(), variance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gpu_media::{AlphaMode, ChannelOrder, DecodedRaster},
        tracking_match::{self, Gray},
    };

    fn encoded_value(x: usize, y: usize) -> u8 {
        let mut value = ((x * 73 + y * 151 + x * y * 19 + (x ^ (y * 11))) % 251) as u8;
        if value < 3 {
            value += 3;
        }
        value
    }

    fn tracking_image(shift: [isize; 2], varying_alpha: bool) -> (DecodedRaster, Gray) {
        let (width, height) = (161usize, 129usize);
        let mut rgba = Vec::with_capacity(width * height * 4);
        let mut gray = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let source_x = x as isize - shift[0];
                let source_y = y as isize - shift[1];
                let value = if source_x >= 0
                    && source_y >= 0
                    && source_x < width as isize
                    && source_y < height as isize
                {
                    encoded_value(source_x as usize, source_y as usize)
                } else {
                    0
                };
                let alpha = if varying_alpha {
                    if (x * 3 + y * 5) % 13 == 0 {
                        0
                    } else {
                        [64, 128, 191, 255][(x * 7 + y * 13) % 4]
                    }
                } else {
                    255
                };
                rgba.extend_from_slice(&[value, value, value, alpha]);
                gray.push(value as f32 / 255.0);
            }
        }
        (
            DecodedRaster::from_packed(
                width as u32,
                height as u32,
                4,
                8,
                true,
                ChannelOrder::Native,
                AlphaMode::Straight,
                rgba,
            )
            .unwrap(),
            Gray {
                width,
                height,
                pixels: gray,
            },
        )
    }

    fn legacy_thumbnail_gray(decoded: &DecodedRaster, width: u32, height: u32) -> Gray {
        let source =
            image::RgbaImage::from_raw(decoded.width, decoded.height, decoded.bytes.to_vec())
                .unwrap();
        let thumbnail = image::imageops::thumbnail(&source, width, height);
        Gray {
            width: thumbnail.width() as usize,
            height: thumbnail.height() as usize,
            pixels: thumbnail
                .pixels()
                .map(|pixel| {
                    (pixel.0[0] as f32 * 0.2126
                        + pixel.0[1] as f32 * 0.7152
                        + pixel.0[2] as f32 * 0.0722)
                        / 255.0
                })
                .collect(),
        }
    }

    #[test]
    fn gpu_tracking_shader_sources_pass_naga_validation() {
        for (label, source) in [
            ("gray", GRAY_WGSL),
            ("raw-gray", RAW_GRAY_WGSL),
            ("half", HALF_WGSL),
            ("score", SCORE_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|failure| panic!("{label} WGSL parse failed: {failure}"));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|failure| panic!("{label} WGSL validation failed: {failure}"));
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn native_gpu_point_tracking_matches_translation_alpha_and_ambiguity_oracles() {
        let (reference_decoded, reference_gray) = tracking_image([0, 0], true);
        let (next_decoded, next_gray) = tracking_image([5, -3], true);
        let reference_pyramid = Pyramid::from_decoded(&reference_decoded, 161, 129, 3).unwrap();
        let next_pyramid = Pyramid::from_decoded(&next_decoded, 161, 129, 3).unwrap();
        let seed = [72.2, 68.7];
        let gpu = track(
            &reference_pyramid,
            &next_pyramid,
            seed,
            seed,
            12,
            18,
            0.7,
            0.0,
        )
        .unwrap();
        let cpu = tracking_match::track_reference(
            &reference_gray.clone().pyramid(3),
            &next_gray.clone().pyramid(3),
            seed,
            seed,
            12,
            18,
            0.7,
            0.0,
        );
        assert!(gpu.valid, "GPU match rejected: {gpu:?}");
        assert!(cpu.valid, "CPU oracle rejected: {cpu:?}");
        assert!(
            (gpu.position[0] - cpu.position[0]).abs() < 0.08,
            "{gpu:?} != {cpu:?}"
        );
        assert!(
            (gpu.position[1] - cpu.position[1]).abs() < 0.08,
            "{gpu:?} != {cpu:?}"
        );
        assert!((gpu.correlation - cpu.correlation).abs() < 2e-4);

        let (scaled_next, _) = tracking_image([10, -6], true);
        let scaled_seed = [seed[0] * 80.0 / 161.0, seed[1] * 64.0 / 129.0];
        let scaled_reference = Pyramid::from_decoded(&reference_decoded, 80, 64, 3).unwrap();
        let scaled_current = Pyramid::from_decoded(&scaled_next, 80, 64, 3).unwrap();
        let scaled_expected = tracking_match::track_reference(
            &legacy_thumbnail_gray(&reference_decoded, 80, 64).pyramid(3),
            &legacy_thumbnail_gray(&scaled_next, 80, 64).pyramid(3),
            scaled_seed,
            scaled_seed,
            6,
            10,
            0.7,
            0.0,
        );
        let scaled_actual = track(
            &scaled_reference,
            &scaled_current,
            scaled_seed,
            scaled_seed,
            6,
            10,
            0.7,
            0.0,
        )
        .unwrap();
        assert!(
            scaled_actual.valid,
            "scaled GPU match rejected: {scaled_actual:?}"
        );
        assert!(
            scaled_expected.valid,
            "scaled CPU oracle rejected: {scaled_expected:?}"
        );
        assert!((scaled_actual.position[0] - scaled_expected.position[0]).abs() < 0.5);
        assert!((scaled_actual.position[1] - scaled_expected.position[1]).abs() < 0.5);

        let (mut flat_image, _) = tracking_image([0, 0], false);
        let mut flat_bytes = flat_image.bytes.to_vec();
        for pixel in flat_bytes.chunks_exact_mut(4) {
            pixel[..3].fill(117);
        }
        flat_image.bytes = Arc::from(flat_bytes);
        let flat = Pyramid::from_decoded(&flat_image, 161, 129, 3).unwrap();
        let flat_match = track(&flat, &flat, seed, seed, 8, 18, 0.7, 0.0).unwrap();
        assert!(
            !flat_match.valid,
            "textureless patch unexpectedly matched: {flat_match:?}"
        );
    }
}
