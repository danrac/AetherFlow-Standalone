//! GPU-resident derivation for image-node texture maps.
//!
//! Input pixels stay on the shared device; the resulting map is a data-role
//! frame that downstream material consumers can sample without a CPU roundtrip.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    texture_maps::{self, Settings},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;

const SHADER: &str = r#"
struct Params {
  width: u32,
  height: u32,
  port: u32,
  invert: u32,
  normal_strength: f32,
  roughness: f32,
  variation: f32,
  height_amount: f32,
  metallic: f32,
  occlusion: f32,
  relief_radius: f32,
  reduction: f32,
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn height_at(x: u32, y: u32) -> f32 {
  let p = textureLoad(source, vec2<i32>(i32(x), i32(y)), 0);
  var luminance = 0.0;
  if p.a > 0.0 {
    luminance = dot(p.rgb / p.a, vec3<f32>(0.2126, 0.7152, 0.0722));
    luminance = clamp(luminance, 0.0, 1.0);
    if params.invert != 0u { luminance = 1.0 - luminance; }
  }
  return clamp(0.5 + (luminance - 0.5) * (0.25 + params.height_amount * 1.75), 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let x = gid.x;
  let y = gid.y;
  let i = vec2<i32>(gid.xy);
  let source_pixel = textureLoad(source, i, 0);
  var luminance = 0.0;
  if source_pixel.a > 0.0 {
    luminance = dot(source_pixel.rgb / source_pixel.a, vec3<f32>(0.2126, 0.7152, 0.0722));
    luminance = clamp(luminance, 0.0, 1.0);
    if params.invert != 0u { luminance = 1.0 - luminance; }
  }
  let current_height = clamp(0.5 + (luminance - 0.5) * (0.25 + params.height_amount * 1.75), 0.0, 1.0);

  var rgb = vec3<f32>(current_height);
  if params.port == 0u {
    let left = x - select(0u, 1u, x > 0u);
    let right = min(x + 1u, params.width - 1u);
    let top = y - select(0u, 1u, y > 0u);
    let bottom = min(y + 1u, params.height - 1u);
    let dx = f32(right - left);
    let dy = f32(bottom - top);
    let nx = -(height_at(right, y) - height_at(left, y)) / dx * params.normal_strength;
    let ny = (height_at(x, bottom) - height_at(x, top)) / dy * params.normal_strength;
    let n = normalize(vec3<f32>(nx, ny, 1.0));
    rgb = n * 0.5 + vec3<f32>(0.5);
  } else if params.port == 1u {
    rgb = vec3<f32>(clamp(params.roughness + (0.5 - luminance) * params.variation, 0.0, 1.0));
  } else if params.port == 2u {
    rgb = vec3<f32>(params.metallic);
  } else if params.port == 3u {
    rgb = vec3<f32>(current_height);
  } else {
    var sum = 0.0;
    var count = 0.0;
    for (var yy = i32(y) - 1; yy <= i32(y) + 1; yy += 1) {
      if yy < 0 || yy >= i32(params.height) { continue; }
      for (var xx = i32(x) - 1; xx <= i32(x) + 1; xx += 1) {
        if xx < 0 || xx >= i32(params.width) { continue; }
        sum += height_at(u32(xx), u32(yy));
        count += 1.0;
      }
    }
    rgb = vec3<f32>(1.0 - clamp(max(sum / count - current_height, 0.0) * params.occlusion * 8.0, 0.0, 1.0));
  }
  textureStore(destination, i, vec4<f32>(rgb, 1.0));
}
// New opt-in mode uses a separate resident preparation pass; legacy entry point
// remains unchanged. Symmetric weighted local log means suppress broad smooth
// illumination without treating the entire dark source as a recess.
fn relief_luma(i: vec2<i32>) -> vec3<f32> {
  let p = textureLoad(source, clamp(i, vec2<i32>(0), vec2<i32>(i32(params.width)-1,i32(params.height)-1)),0);
  if p.a <= 0.00001 { return vec3<f32>(0.5,log(0.5),0.0); }
  let y = clamp(dot(p.rgb/p.a,vec3<f32>(0.2126,0.7152,0.0722)),0.0,1.0);
  return vec3<f32>(y,log(max(y,0.015)),1.0);
}
fn mean_log(i:vec2<i32>, radius:i32, center:f32)->f32 {
  var sum=0.0;var mass=0.0;
  for(var y=-1;y<=1;y+=1){for(var x=-1;x<=1;x+=1){
    let p=relief_luma(i+vec2<i32>(x,y)*radius);
    let k=select(1.0,2.0,x==0)*select(1.0,2.0,y==0)*p.z;
    sum+=(center+clamp(p.y-center,-0.65,0.65))*k;mass+=k;
  }}
  if mass<=0.0{return center;}return sum/mass;
}
@compute @workgroup_size(8,8,1)
fn relief_prepare(@builtin(global_invocation_id) gid:vec3<u32>){
  if gid.x>=params.width||gid.y>=params.height{return;}
  let i=vec2<i32>(gid.xy);let p=relief_luma(i);
  if p.z==0.0{textureStore(destination,i,vec4<f32>(0.0,0.0,0.0,1.0));return;}
  let wide=i32(params.relief_radius);let small=max(1,wide/4);
  let low=mean_log(i,small,p.y);let broad=mean_log(i,wide,p.y);
  let detail=p.y-low;let mids=low-broad;
  let centered=clamp((1.0-params.reduction)*(p.x-0.5)+params.reduction*(0.45*mids+0.30*detail),-0.5,0.5);
  let activity=clamp(abs(detail)*1.8+abs(mids)*0.35,0.0,1.0);
  textureStore(destination,i,vec4<f32>(select(centered,-centered,params.invert!=0u),activity,1.0,1.0));
}
fn estimated_at(i:vec2<i32>,center:f32)->f32{
  let p=textureLoad(source,clamp(i,vec2<i32>(0),vec2<i32>(i32(params.width)-1,i32(params.height)-1)),0);
  return select(center,p.x,p.z>0.0);
}
fn cavity_at(i:vec2<i32>,center:f32,rad:i32)->f32{
  let avg=(estimated_at(i-vec2<i32>(rad,0),center)+estimated_at(i+vec2<i32>(rad,0),center)+estimated_at(i-vec2<i32>(0,rad),center)+estimated_at(i+vec2<i32>(0,rad),center))*0.25;
  return max(avg-center,0.0);
}
@compute @workgroup_size(8,8,1)
fn relief_output(@builtin(global_invocation_id) gid:vec3<u32>){
  if gid.x>=params.width||gid.y>=params.height{return;}
  let i=vec2<i32>(gid.xy);let p=textureLoad(source,i,0);let center=p.x;
  var rgb=vec3<f32>(clamp(0.5+center*2.0*params.height_amount,0.0,1.0));
  if params.port==0u{
    let dx=f32(min(i.x+1,i32(params.width)-1)-max(i.x-1,0));let dy=f32(min(i.y+1,i32(params.height)-1)-max(i.y-1,0));
    let gain=params.normal_strength*f32(min(params.width,params.height))/256.0;
    let nx=-(estimated_at(i+vec2<i32>(1,0),center)-estimated_at(i-vec2<i32>(1,0),center))/dx*gain;
    let ny=(estimated_at(i+vec2<i32>(0,1),center)-estimated_at(i-vec2<i32>(0,1),center))/dy*gain;
    rgb=select(vec3<f32>(0.5,0.5,1.0),normalize(vec3<f32>(nx,ny,1.0))*0.5+vec3<f32>(0.5),p.z>0.0);
  }else if params.port==1u{rgb=vec3<f32>(clamp(params.roughness+params.variation*p.y,0.0,1.0));}
  else if params.port==2u{rgb=vec3<f32>(params.metallic);}
  else if params.port==4u{
    let wide=i32(params.relief_radius);let small=max(1,wide/4);
    rgb=vec3<f32>(select(1.0,clamp(1.0-params.occlusion*(3.0*cavity_at(i,center,small)+1.5*cavity_at(i,center,wide)),0.0,1.0),p.z>0.0));
  }
  textureStore(destination,i,vec4<f32>(rgb,1.0));
}
"#;

static PIPELINE: OnceLock<Mutex<[Option<Arc<wgpu::ComputePipeline>>;3]>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-texture-map", &message.to_string())
}

fn pipeline(context: &GpuContext, mode: usize) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_TEXTURE_MAP_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache[mode].as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_TEXTURE_MAP_ERROR", "shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache[mode].as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let bgl = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("resident texture-map ABI"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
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
                        min_binding_size: std::num::NonZeroU64::new(48),
                    },
                    count: None,
                },
            ],
        });
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resident texture-map pipeline layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resident texture-map shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
    let created = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("resident texture-map pipeline"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some(["main","relief_prepare","relief_output"][mode]),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    cache[mode] = Some(created.clone());
    Ok(created)
}

/// Derive one material map from a resident color image without CPU pixel access.
pub fn derive(
    input: &GpuFrame,
    settings: &Settings,
    port: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let Some(port_index) = texture_maps::PORTS
        .iter()
        .position(|candidate| *candidate == port)
    else {
        return Err(fail("INVALID_VALUE", "unknown texture-map port"));
    };
    let width = input.width();
    let height = input.height();
    let bytes = (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "frame size overflow"))?;
    if !settings.valid()
        || input.role() != ImageRole::Color
        || width < 2
        || height < 2
        || bytes > MAX_FRAME_BYTES
        || (settings.relief.is_some() && bytes > MAX_FRAME_BYTES/2)
    {
        return Err(fail(
            "INVALID_VALUE",
            "requires a bounded color frame at least 2 by 2 and valid settings",
        ));
    }
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    let context = input.context();
    let relief=settings.relief.as_ref().filter(|_|port_index!=2);
    let mode=if relief.is_some(){2}else{0};
    let main_pipeline = pipeline(&context,mode)?;
    let intermediate=relief.map(|_|create_frame_texture(&context,width,height,"resident bounded relief estimate"));
    let prepare_pipeline=if relief.is_some(){Some(pipeline(&context,1)?)}else{None};
    let output = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "resident texture map",
    ));
    let source_view = input.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let (radius,reduction)=relief.map(|r|(texture_maps::relief_radii(width,height,r).1 as f32,r.illumination_reduction as f32)).unwrap_or((0.,0.));
    let params = [width, height, port_index as u32, u32::from(settings.invert)]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain((settings.normal_strength as f32).to_le_bytes())
        .chain((settings.roughness as f32).to_le_bytes())
        .chain((settings.variation as f32).to_le_bytes())
        .chain((settings.height as f32).to_le_bytes())
        .chain((settings.metallic as f32).to_le_bytes())
        .chain((settings.occlusion as f32).to_le_bytes())
        .chain(radius.to_le_bytes())
        .chain(reduction.to_le_bytes())
        .collect::<Vec<_>>();
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("resident texture-map parameters"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let intermediate_view=intermediate.as_ref().map(|t|t.create_view(&Default::default()));
    let bind=|p:&wgpu::ComputePipeline,a:&wgpu::TextureView,b:&wgpu::TextureView|context.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("resident texture-map bind group"),layout:&p.get_bind_group_layout(0),entries:&[
            wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(a)},
            wgpu::BindGroupEntry{binding:1,resource:wgpu::BindingResource::TextureView(b)},
            wgpu::BindGroupEntry{binding:2,resource:params_buffer.as_entire_binding()},
        ]
    });
    let mut encoder = context.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {label:Some("resident texture-map dispatch")});
    if let (Some(p),Some(v))=(&prepare_pipeline,&intermediate_view) {
        let group=bind(p,&source_view,v);let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("resident relief preparation"),timestamp_writes:None});
        pass.set_pipeline(p);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(width.div_ceil(8),height.div_ceil(8),1);
    }
    if cancelled(){return Err(fail("RENDER_SUPERSEDED","render canceled"));}
    {
        let group=bind(&main_pipeline,intermediate_view.as_ref().unwrap_or(&source_view),&output_view);let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("resident texture-map dispatch"),timestamp_writes:None});
        pass.set_pipeline(&main_pipeline);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(width.div_ceil(8),height.div_ceil(8),1);
    }
    context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    let role = match port_index {
        0 => ImageRole::Normal,
        1 => ImageRole::Roughness,
        2 => ImageRole::Metallic,
        3 => ImageRole::Height,
        _ => ImageRole::Occlusion,
    };
    GpuFrame::from_texture(
        context,
        output,
        width,
        height,
        input.time(),
        role,
        input.depth(),
        input.hdr(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Image;

    #[test]
    fn texture_map_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(SHADER)
            .unwrap_or_else(|error| panic!("texture-map WGSL parse failed: {error}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("texture-map WGSL validation failed: {error}"));
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn resident_texture_maps_match_cpu_reference_for_all_ports() {
        let image = Image {
            role: ImageRole::Color,
            width: 4,
            height: 3,
            time: crate::document::Time::new(3, 2).unwrap(),
            pixels: (0..12)
                .map(|index| {
                    let x = (index % 4) as f32;
                    let y = (index / 4) as f32;
                    let alpha = if index == 5 { 0.0 } else { 0.75 };
                    [
                        x / 5.0 * alpha,
                        y / 4.0 * alpha,
                        (x + y) / 9.0 * alpha,
                        alpha,
                    ]
                })
                .collect(),
        };
        let settings = Settings {
            normal_strength: 2.3,
            roughness: 0.4,
            variation: 0.35,
            height: 0.72,
            metallic: 0.61,
            occlusion: 0.45,
            invert: true,
            relief: None,
        };
        let input = GpuFrame::upload_image(&image, 32, true).unwrap();
        for port in texture_maps::PORTS {
            let actual = derive(&input, &settings, port, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            let expected = texture_maps::derive(&image, &settings, port).unwrap();
            assert_eq!(actual.role, expected.role, "port {port}");
            assert_eq!(
                (actual.width, actual.height, actual.time),
                (4, 3, image.time)
            );
            for (pixel_index, (actual, expected)) in
                actual.pixels.iter().zip(&expected.pixels).enumerate()
            {
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() <= 2.0e-5,
                        "port {port}, pixel {pixel_index}, channel {channel}: GPU {} != CPU {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
        }
    }
}
