//! Resident binary operations used by image-node graph evaluation.
//!
//! These operators consume and produce shared RGBA32F `GpuFrame`s. They do
//! not map frame pixels back to the CPU.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphOpDispatchReport {
    pub width: u32,
    pub height: u32,
    pub mode: u32,
}

thread_local! {
    static DISPATCH_REPORTS: std::cell::RefCell<Vec<GraphOpDispatchReport>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Clear calling-thread graph operation dispatch telemetry before a render.
pub fn clear_dispatch_reports() {
    DISPATCH_REPORTS.with(|values| values.borrow_mut().clear());
}

/// Take dimensions and operator IDs captured on this render thread.
pub fn take_dispatch_reports() -> Vec<GraphOpDispatchReport> {
    DISPATCH_REPORTS.with(|values| std::mem::take(&mut *values.borrow_mut()))
}

const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;

const GRAPH_OPS_WGSL: &str = r#"
struct Params { width:u32, height:u32, depth:u32, mode:u32, amount:f32, softness:f32 }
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
fn composite_pixel(dst:vec4<f32>, src:vec4<f32>, mode:u32)->vec4<f32> {
  let a=src.a; let b=dst.a;
  if mode==0u { return src+dst*(1.0-a); }
  var result=vec4<f32>(0.0,0.0,0.0,a+b*(1.0-a));
  for(var i=0u;i<3u;i=i+1u){
    let s=select(0.0,src[i]/a,a>0.0);
    let d=select(0.0,dst[i]/b,b>0.0);
    var mixed=s;
    switch mode {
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

fn map_channel(pixel:vec4<f32>,channel:u32)->f32 {
    if channel<4u { return pixel[channel]; }
    let rgb=pixel.rgb/select(1.0,pixel.a,pixel.a>0.0);
    let high=max(rgb.r,max(rgb.g,rgb.b));
    let low=min(rgb.r,min(rgb.g,rgb.b));
    if channel==4u {return dot(pixel.rgb,vec3<f32>(0.2126,0.7152,0.0722));}
    if channel==5u {return (high+low)*0.5*pixel.a;}
    let chroma=high-low;
    if chroma<=1e-6 {return 0.0;}
    if channel==7u {return chroma/max(1e-6,1.0-abs(high+low-1.0))*pixel.a;}
    var hue=(rgb.r-rgb.g)/chroma+4.0;
    if high==rgb.r {hue=(rgb.g-rgb.b)/chroma;}
    else if high==rgb.g {hue=(rgb.b-rgb.r)/chroma+2.0;}
    return fract(hue/6.0)*pixel.a;
}

fn gradient_guide(p:vec2<i32>,channel:u32)->f32 {
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    return map_channel(textureLoad(backdrop,clamp(p,vec2<i32>(0),last),0),channel);
}

fn vector_sample(p:vec2<f32>)->vec4<f32> {
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let xy=clamp(p,vec2<f32>(0.0),vec2<f32>(last));
    let i=vec2<i32>(floor(xy));
    let j=min(i+1,last);
    let f=fract(xy);
    return mix(mix(textureLoad(source,i,0),textureLoad(source,vec2<i32>(j.x,i.y),0),f.x),
        mix(textureLoad(source,vec2<i32>(i.x,j.y),0),textureLoad(source,j,0),f.x),f.y);
}

fn vector_blur_pixel(p:vec2<i32>,primary:vec4<f32>,guide:vec4<f32>)->vec4<f32> {
    let encoded=params.mode-5622u;
    let kind=encoded%5u;
    let channel=encoded/5u%8u;
    let smoothing=i32(encoded/40u+1u);
    var theta=params.softness;
    var size=params.amount;
    if kind<3u {
        let x=vec2<i32>(smoothing,0);
        let y=vec2<i32>(0,smoothing);
        let gradient=vec2<f32>(gradient_guide(p+x,channel)-gradient_guide(p-x,channel),
            gradient_guide(p+y,channel)-gradient_guide(p-y,channel))/(2.0*f32(smoothing));
        let magnitude=length(gradient);
        if magnitude<1e-6 {return primary;}
        theta+=atan2(gradient.y,gradient.x)+select(1.5707963,0.0,kind==2u);
        if kind!=1u {size*=min(1.0,magnitude*10.0);}
    } else {
        let field=clamp(map_channel(guide,channel),0.0,1.0);
        theta+=field*6.2831853;
        if kind==4u {size*=field;}
    }
    if size<0.01 {return primary;}
    let offset=vec2<f32>(cos(theta),sin(theta))*size;
    var color=vec4<f32>(0.0);
    for (var i=0u;i<9u;i+=1u) {
        color+=vector_sample(vec2<f32>(p)+offset*(f32(i)/8.0-0.5));
    }
    return color/9.0;
}

fn mapped_blur_pixel(p:vec2<i32>, primary:vec4<f32>, guide:vec4<f32>) -> vec4<f32> {
    let mode = params.mode - 5618u;
    let direction = select(vec2<f32>(1.0,0.0),vec2<f32>(0.0,1.0),(mode & 1u)!=0u);
    let luma = clamp(dot(guide.rgb,vec3<f32>(0.2126,0.7152,0.0722)),0.0,1.0);
    let radius = params.amount*select(luma,1.0-luma,(mode & 2u)!=0u);
    if radius <= 0.01 { return primary; }
    let last = vec2<f32>(f32(params.width-1u),f32(params.height-1u));
    var sum = primary*0.22702703;
    for (var tap = 1u; tap <= 4u; tap += 1u) {
        let weights = array<f32,4>(0.19459459,0.12162162,0.05405405,0.016216217);
        let delta = direction*radius*(f32(tap)*0.25);
        let a = vec2<i32>(round(clamp(vec2<f32>(p)-delta,vec2<f32>(0.0),last)));
        let b = vec2<i32>(round(clamp(vec2<f32>(p)+delta,vec2<f32>(0.0),last)));
        sum += (textureLoad(source,a,0)+textureLoad(source,b,0))*weights[tap-1u];
    }
    return sum;
}

fn stereo_tap(p: vec2<i32>, right: bool, swap: bool) -> vec4<f32> {
    if any(p < vec2<i32>(0)) || any(p >= vec2<i32>(i32(params.width),i32(params.height))) {
        return vec4<f32>(0.0);
    }
    if right != swap { return textureLoad(backdrop,p,0); }
    return textureLoad(source,p,0);
}

fn stereo_sample(p: vec2<f32>, right: bool, swap: bool) -> vec4<f32> {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let a = mix(stereo_tap(i,right,swap),stereo_tap(i+vec2<i32>(1,0),right,swap),f.x);
    let b = mix(stereo_tap(i+vec2<i32>(0,1),right,swap),stereo_tap(i+vec2<i32>(1,1),right,swap),f.x);
    return mix(a,b,f.y);
}

fn stereo_pixel(p: vec2<i32>) -> vec4<f32> {
    let flags = params.mode - 5600u;
    let view = flags % 9u;
    let swap = flags >= 9u;
    let left_offset = vec2<f32>(-params.amount * 0.5, 0.0);
    let right_offset = vec2<f32>(params.amount * 0.5, -params.softness);
    let pos = vec2<f32>(p);
    if view == 0u || view == 1u {
        let axis = u32(view == 1u);
        let extent = vec2<f32>(f32(params.width), f32(params.height))[axis];
        let split = floor(extent * 0.5);
        let right = pos[axis] >= split;
        let panel = select(split, extent - split, right);
        var uv = pos;
        uv[axis] = clamp((pos[axis] - select(0.0, split, right) + 0.5) * extent / max(1.0,panel) - 0.5,0.0,extent-1.0);
        return stereo_sample(uv + select(left_offset,right_offset,right),right,swap);
    }
    if view == 2u {
        let right = (p.y & 1) != 0;
        return stereo_sample(pos + select(left_offset,right_offset,right),right,swap);
    }
    let a = stereo_sample(pos+left_offset,false,swap);
    let b = stereo_sample(pos+right_offset,true,swap);
    let left = a.rgb / select(1.0,a.a,a.a>0.0);
    let right = b.rgb / select(1.0,b.a,b.a>0.0);
    let weights = vec3<f32>(0.2126,0.7152,0.0722);
    let la = dot(left,weights);
    let lb = dot(right,weights);
    let alpha = max(a.a,b.a);
    var rgb = abs(left-right);
    switch view {
        case 3u: { rgb=vec3<f32>(la,lb,0.0); }
        case 4u: { rgb=vec3<f32>(la,0.0,lb); }
        case 5u: { rgb=vec3<f32>(mix(left.r,la,0.35),right.g,right.b); }
        case 6u: { rgb=vec3<f32>(mix(la,left.r,0.175),lb,0.0); }
        case 7u: { rgb=vec3<f32>(mix(la,left.r,0.175),0.0,lb); }
        default: {}
    }
    return vec4<f32>(rgb*alpha,alpha);
}

fn extract_channel(pixel: vec4<f32>, channel: u32, invert: bool) -> vec4<f32> {
    if channel == 0u {
        return select(pixel, vec4<f32>(vec3<f32>(pixel.a) - pixel.rgb, pixel.a), invert);
    }
    var gray = pixel.a;
    if channel == 1u {
        gray = dot(pixel.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    } else if channel < 5u {
        gray = pixel[channel - 2u];
    }
    return vec4<f32>(vec3<f32>(select(gray, 1.0 - gray, invert)), 1.0);
}

fn calculations_pixel(primary: vec4<f32>, other: vec4<f32>) -> vec4<f32> {
    let settings = params.mode - 416u;
    let first = settings % 6u;
    let second = settings / 6u % 6u;
    let blend = settings / 36u % 9u;
    let flags = settings / 324u;
    var value = extract_channel(primary, first, (flags & 1u) != 0u);
    if (flags & 8u) != 0u {
        let overlay = extract_channel(other, second, (flags & 2u) != 0u) * params.amount;
        value = composite_pixel(value, overlay, blend);
    }
    if (flags & 4u) != 0u && value.a > 0.0 {
        value = vec4<f32>(value.rgb * (primary.a / value.a), primary.a);
    }
    return value;
}

fn channel_math(a: f32, b: f32, operation: u32, overflow: u32) -> f32 {
    let qa = u32(round(clamp(a, 0.0, 1.0) * 255.0));
    let qb = u32(round(clamp(b, 0.0, 1.0) * 255.0));
    var v = b;
    switch operation {
        case 1u: { v = a + b; }
        case 2u: { v = a - b; }
        case 3u: { v = a * b; }
        case 4u: { v = abs(a - b); }
        case 5u: { v = f32(qa & qb) / 255.0; }
        case 6u: { v = f32(qa | qb) / 255.0; }
        case 7u: { v = f32(qa ^ qb) / 255.0; }
        case 8u, 11u: { v = max(a, b); }
        case 9u, 10u: { v = min(a, b); }
        case 12u: { v = a + b - a * b; }
        case 13u: { v = select(2.0 * a * b, 1.0 - 2.0 * (1.0-a) * (1.0-b), a >= 0.5); }
        case 14u: { v = select(2.0 * a * b, 1.0 - 2.0 * (1.0-a) * (1.0-b), b >= 0.5); }
        default: {}
    }
    if overflow == 1u {
        if v < 0.0 || v > 1.0 { return fract(v); }
        return v;
    }
    if overflow == 2u {
        if operation == 1u { v *= 0.5; }
        if operation == 2u { v = (v + 1.0) * 0.5; }
    }
    return clamp(v, 0.0, 1.0);
}

fn compound_pixel(primary: vec4<f32>, other: vec4<f32>) -> vec4<f32> {
    let mode = params.mode - 281u;
    let operation = mode % 15u;
    let channels = mode / 15u % 3u;
    let overflow = mode / 45u;
    var a = primary.rgb / select(1.0, primary.a, primary.a > 0.0);
    let b = other.rgb / select(1.0, other.a, other.a > 0.0);
    var alpha = primary.a;
    if channels != 2u {
        for (var channel = 0u; channel < 3u; channel += 1u) {
            a[channel] = channel_math(a[channel], b[channel], operation, overflow);
        }
    }
    if channels != 0u {
        alpha = channel_math(primary.a, other.a, operation, overflow);
    }
    return mix(vec4<f32>(a * alpha, alpha), primary, params.amount);
}

fn lightness_color(hue_source: vec3<f32>, saturation_source: vec3<f32>, lightness: f32) -> vec3<f32> {
    let hue_bottom = min(hue_source.r, min(hue_source.g, hue_source.b));
    let hue_top = max(hue_source.r, max(hue_source.g, hue_source.b));
    let sat_bottom = min(saturation_source.r, min(saturation_source.g, saturation_source.b));
    let sat_top = max(saturation_source.r, max(saturation_source.g, saturation_source.b));
    let sat_range = 1.0 - abs(sat_top + sat_bottom - 1.0);
    let saturation = clamp((sat_top - sat_bottom) / max(sat_range, 1e-6), 0.0, 1.0);
    let chroma = (1.0 - abs(2.0 * lightness - 1.0)) * saturation;
    var hue = vec3<f32>(1.0, 0.0, 0.0);
    if hue_top > hue_bottom {
        hue = (hue_source - vec3<f32>(hue_bottom)) / (hue_top - hue_bottom);
    }
    return vec3<f32>(lightness - chroma * 0.5) + chroma * hue;
}

fn blend_with_image(primary: vec4<f32>, other: vec4<f32>) -> vec4<f32> {
    var result = other;
    switch params.mode - 276u {
        case 1u, 2u: {
            result = primary;
            if primary.a > 0.0 && other.a > 0.0 {
                let c = clamp(primary.rgb / primary.a, vec3<f32>(0.0), vec3<f32>(1.0));
                let d = clamp(other.rgb / other.a, vec3<f32>(0.0), vec3<f32>(1.0));
                let lightness = (min(c.r, min(c.g, c.b)) + max(c.r, max(c.g, c.b))) * 0.5;
                let rgb = lightness_color(d, select(d, c, params.mode == 278u), lightness);
                result = mix(primary, vec4<f32>(rgb * primary.a, primary.a), other.a);
            }
        }
        case 3u: { result = vec4<f32>(min(primary.rgb, other.rgb), primary.a); }
        case 4u: { result = max(primary, other); }
        default: {}
    }
    return mix(result, primary, params.amount);
}

fn echo_pixel(accumulated: vec4<f32>, sample: vec4<f32>) -> vec4<f32> {
    let weighted = sample * params.amount;
    var result = weighted;
    if params.softness < 1.0 {
        switch params.mode - 269u {
            case 1u: { result = max(accumulated, weighted); }
            case 2u: { result = min(accumulated, weighted); }
            case 3u: { result = accumulated + weighted - accumulated * weighted; }
            case 4u: { result = weighted + accumulated * (1.0 - weighted.a); }
            case 5u: { result = accumulated + weighted * (1.0 - accumulated.a); }
            default: { result = accumulated + weighted; }
        }
    }
    if params.softness == 1.0 || params.softness == -1.0 {
        result = vec4<f32>(max(result.rgb, vec3<f32>(0.0)), clamp(result.a, 0.0, 1.0));
    }
    return result;
}

fn temporal_delta(current: vec4<f32>, reference: vec4<f32>) -> vec4<f32> {
    let a=current.a;
    let b=reference.a;
    let color=current.rgb/select(1.0,a,a>0.0);
    let other=reference.rgb/select(1.0,b,b>0.0);
    let diff=color-other;
    let gain=params.amount;
    var rgb=clamp(select(0.5+0.5*diff*gain,abs(diff)*gain,params.softness>0.5),
        vec3<f32>(0.0),vec3<f32>(1.0));
    var alpha=a;
    switch params.mode-260u {
        case 1u: { alpha=b; }
        case 2u: { alpha=(a+b)*0.5; }
        case 3u: { alpha=max(a,b); }
        case 4u: { alpha=1.0; }
        case 5u: { alpha=(max(rgb.r,max(rgb.g,rgb.b))+min(rgb.r,min(rgb.g,rgb.b)))*0.5; }
        case 6u: { alpha=max(rgb.r,max(rgb.g,rgb.b)); }
        case 7u: { alpha=abs(a-b)*gain; }
        case 8u: { alpha=abs(a-b)*gain; rgb=vec3<f32>(1.0); }
        default: {}
    }
    alpha=clamp(alpha,0.0,1.0);
    return vec4<f32>(rgb*alpha,alpha);
}

fn displacement_component(value: vec4<f32>, channel: u32) -> f32 {
    let rgb=clamp(value.rgb/select(1.0,value.a,value.a>0.0),vec3<f32>(0.0),vec3<f32>(1.0));
    if channel<3u { return rgb[channel]; }
    if channel==3u { return value.a; }
    if channel==4u { return dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)); }
    if channel==8u { return 1.0; }
    if channel>=9u { return 0.5; }
    let hi=max(rgb.r,max(rgb.g,rgb.b));
    let lo=min(rgb.r,min(rgb.g,rgb.b));
    let delta=hi-lo;
    let light=(hi+lo)*0.5;
    if channel==6u { return light; }
    if delta<=1e-7 { return 0.0; }
    if channel==7u { return delta/max(1e-7,1.0-abs(2.0*light-1.0)); }
    var sector=(rgb.g-rgb.b)/delta;
    if hi==rgb.g { sector=2.0+(rgb.b-rgb.r)/delta; }
    if hi==rgb.b { sector=4.0+(rgb.r-rgb.g)/delta; }
    return fract(sector/6.0);
}

fn displacement_tap(p: vec2<i32>,wrap: bool) -> vec4<f32> {
    let size=vec2<i32>(i32(params.width),i32(params.height));
    if wrap {
        return textureLoad(source,(p%size+size)%size,0);
    }
    if any(p<vec2<i32>(0)) || any(p>=size) { return vec4<f32>(0.0); }
    return textureLoad(source,p,0);
}

fn displaced_pixel(pixel: vec2<i32>, guide: vec4<f32>, source_pixel:vec4<f32>) -> vec4<f32> {
    let options=params.mode-18u;
    let wrap=options/121u==1u;
    let x=(displacement_component(guide,options%11u)-0.5)*2.0*params.amount;
    let y=(displacement_component(guide,(options/11u)%11u)-0.5)*2.0*params.softness;
    if x==0.0 && y==0.0 { return source_pixel; }
    let sample=vec2<f32>(pixel)+vec2<f32>(x,y);
    let start=vec2<i32>(floor(sample));
    let frac=fract(sample);
    let a=mix(displacement_tap(start,wrap),displacement_tap(start+vec2<i32>(1,0),wrap),frac.x);
    let b=mix(displacement_tap(start+vec2<i32>(0,1),wrap),displacement_tap(start+vec2<i32>(1,1),wrap),frac.x);
    return mix(a,b,frac.y);
}

fn texture_height(p: vec2<i32>) -> f32 {
    let maximum = vec2<i32>(i32(params.width), i32(params.height)) - 1;
    let rgb = textureLoad(backdrop, clamp(p, vec2<i32>(0), maximum), 0).rgb;
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn texture_relief(p: vec2<i32>, pixel: vec4<f32>) -> vec4<f32> {
    let gx = texture_height(p + vec2<i32>(1, 0)) - texture_height(p - vec2<i32>(1, 0));
    let gy = texture_height(p + vec2<i32>(0, 1)) - texture_height(p - vec2<i32>(0, 1));
    let direction = vec2<f32>(cos(params.softness), -sin(params.softness));
    let gain = max(0.0, 1.0 - 2.0 * params.amount * dot(vec2<f32>(gx, gy), direction));
    return vec4<f32>(pixel.rgb * gain, pixel.a);
}

fn environment_height(pixel: vec2<i32>) -> f32 {
    let last = vec2<i32>(i32(params.width), i32(params.height)) - 1;
    let rgba = textureLoad(source, clamp(pixel, vec2<i32>(0), last), 0);
    return 0.5 * (rgba.a + dot(rgba.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)));
}

fn environment_cross(ray: vec3<f32>) -> vec4<f32> {
    let axes = abs(ray);
    var tile = vec2<f32>(1.0, 1.0);
    var xy = vec2<f32>(0.0);
    if axes.x >= max(axes.y, axes.z) {
        tile.x = select(0.0, 2.0, ray.x > 0.0);
        xy = vec2<f32>(select(ray.z, -ray.z, ray.x > 0.0), ray.y) / axes.x;
    } else if axes.y >= axes.z {
        tile.y = select(0.0, 2.0, ray.y > 0.0);
        xy = vec2<f32>(ray.x, select(-ray.z, ray.z, ray.y > 0.0)) / axes.y;
    } else {
        tile.y = select(3.0, 1.0, ray.z > 0.0);
        xy = vec2<f32>(ray.x, select(-ray.y, ray.y, ray.z > 0.0)) / axes.z;
    }
    return vec4<f32>(tile, xy * 0.5 + 0.5);
}

fn environment_tap(pixel: vec2<i32>, low: vec2<i32>, high: vec2<i32>, wrap: bool) -> vec4<f32> {
    var pos = clamp(pixel, low, high);
    if wrap {
        let width = high.x - low.x + 1;
        let x = pixel.x - low.x;
        pos.x = low.x + (x % width + width) % width;
    }
    return textureLoad(backdrop, pos, 0);
}

fn environment_color(ray: vec3<f32>, mapping: u32, filtered: bool) -> vec4<f32> {
    let size = vec2<i32>(i32(params.width), i32(params.height));
    let pi = 3.14159265;
    var origin = vec2<i32>(0);
    var extent = size;
    var uv = vec2<f32>(0.5 + atan2(ray.x, ray.z) / (2.0 * pi), 0.5 + asin(clamp(ray.y, -1.0, 1.0)) / pi);
    if mapping == 1u {
        uv = vec2<f32>(0.5) + ray.xy / (2.0 * max(length(ray + vec3<f32>(0.0,0.0,1.0)),1e-5));
    } else if mapping == 2u {
        let cross = environment_cross(ray);
        let tiles = vec2<f32>(3.0, 4.0);
        origin = vec2<i32>(floor(cross.xy * vec2<f32>(size) / tiles));
        let boundary = vec2<i32>(floor((cross.xy + 1.0) * vec2<f32>(size) / tiles));
        extent = max(boundary - origin, vec2<i32>(1));
        uv = cross.zw;
    }
    let last = min(origin + extent - 1, size - 1);
    let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(extent) + vec2<f32>(origin) - 0.5;
    let wrap = mapping == 0u;
    if !filtered {
        return environment_tap(vec2<i32>(floor(p + 0.5)), origin, last, wrap);
    }
    let low = vec2<i32>(floor(p));
    let f = fract(p);
    return mix(
        mix(environment_tap(low, origin, last, wrap),
            environment_tap(low + vec2<i32>(1, 0), origin, last, wrap), f.x),
        mix(environment_tap(low + vec2<i32>(0, 1), origin, last, wrap),
            environment_tap(low + 1, origin, last, wrap), f.x), f.y);
}

fn environment_pixel(p: vec2<i32>, src: vec4<f32>) -> vec4<f32> {
    if src.a <= 0.0 { return vec4<f32>(0.0); }
    let options = params.mode - 6020u;
    let gradient = vec2<f32>(
        environment_height(p + vec2<i32>(1, 0)) - environment_height(p - vec2<i32>(1, 0)),
        environment_height(p + vec2<i32>(0, 1)) - environment_height(p - vec2<i32>(0, 1)));
    let normal = normalize(vec3<f32>(-gradient * params.amount * 0.1, 1.0));
    let reflected = reflect(vec3<f32>(0.0, 0.0, -1.0), normal);
    let sc = vec2<f32>(sin(params.softness), cos(params.softness));
    let ray = vec3<f32>(sc.y * reflected.x + sc.x * reflected.z, reflected.y,
        sc.y * reflected.z - sc.x * reflected.x);
    let rgba = environment_color(ray, options % 3u, options >= 3u);
    return vec4<f32>(rgba.rgb * (src.a / max(rgba.a, 0.001)), src.a);
}

fn guide_tile_average(gid: vec2<u32>) -> vec4<f32> {
    let grid = vec2<u32>(params.width, params.height);
    let original_size = textureDimensions(backdrop);
    let low = gid * original_size / grid;
    let high = (gid + 1u) * original_size / grid;
    var sum = vec4<f32>(0.0);
    for (var y = low.y; y < high.y; y += 1u) {
        for (var x = low.x; x < high.x; x += 1u) {
            sum += textureLoad(backdrop, vec2<i32>(i32(x), i32(y)), 0);
        }
    }
    return sum;
}

fn guide_total() -> vec4<f32> {
    let extent = textureDimensions(backdrop);
    var sum = vec4<f32>(0.0);
    for (var y = 0u; y < extent.y; y += 1u) {
        for (var x = 0u; x < extent.x; x += 1u) {
            sum += textureLoad(backdrop, vec2<i32>(i32(x), i32(y)), 0);
        }
    }
    return sum;
}

fn color_link_pixel(original: vec4<f32>) -> vec4<f32> {
    let reference = textureLoad(backdrop, vec2<i32>(0), 0);
    if reference.a <= 0.0 || original.a <= 0.0 { return original; }
    let sampled = reference.rgb / reference.a;
    let color = original.rgb / original.a;
    var result = sampled;
    switch params.mode-6042u {
        case 1u: { result = color * sampled; }
        case 2u: { result = 1.0 - (1.0-color)*(1.0-sampled); }
        default: {}
    }
    if params.softness < 0.5 {
        result = clamp(result, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(mix(color,result,params.amount)*original.a,original.a);
}

@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
  if gid.x>=params.width||gid.y>=params.height{return;}
  let p=vec2<i32>(gid.xy);
  if params.mode==6040u {
    textureStore(destination,p,guide_tile_average(gid.xy));
    return;
  }
  if params.mode==6041u {
    textureStore(destination,p,guide_total());
    return;
  }
  let first=textureLoad(source,p,0);
  if params.mode>=6500u && params.mode<=6504u {
    let second=textureLoad(backdrop,p,0);
    textureStore(destination,p,quantize_pixel(composite_pixel(second,first,params.mode)));
    return;
  }
  if params.mode>=6042u {
    textureStore(destination,p,quantize_pixel(color_link_pixel(first)));
    return;
  }
  let second=textureLoad(backdrop,p,0);
  var out=vec4<f32>(0.0);
  if params.mode<=8u {
    out=composite_pixel(second,first,params.mode);
  } else if params.mode==13u {
    out=mix(second,first,params.amount);
  } else if params.mode>=6020u {
    out=environment_pixel(p,first);
  } else if params.mode==6000u {
    out=texture_relief(p,first);
  } else if params.mode>=5622u {
    out=vector_blur_pixel(p,first,second);
  } else if params.mode>=5618u {
    out=mapped_blur_pixel(p,first,second);
  } else if params.mode>=5600u {
    out=stereo_pixel(p);
  } else if params.mode>=416u {
    out=calculations_pixel(first,second);
  } else if params.mode>=281u {
    out=compound_pixel(first,second);
  } else if params.mode>=276u {
    out=blend_with_image(first,second);
  } else if params.mode>=269u {
    out=echo_pixel(first,second);
  } else if params.mode>=260u {
    out=temporal_delta(first,second);
  } else if params.mode>=18u {
    out=displaced_pixel(p,second,first);
  } else if params.mode>=16u {
    let guide=second.rgb/select(1.0,second.a,second.a>0.0);
    let luma=clamp(dot(guide,vec3<f32>(0.2126,0.7152,0.0722)),0.0,1.0);
    let level=select(luma,1.0-luma,params.mode==17u);
    let completion=params.amount;
    let softness=params.softness;
    var weight=select(select(0.0,1.0,level>=completion),
        clamp((level-completion*(1.0+softness)+softness)/max(softness,1e-8),0.0,1.0),softness>0.0);
    if completion>=1.0 { weight=0.0; }
    out=first*weight;
  } else if params.mode>=14u {
    let straight_first = first.rgb / select(1.0, first.a, first.a>0.0);
    let straight_second = second.rgb / select(1.0, second.a, second.a>0.0);
    let rgb = abs(straight_first-straight_second);
    let distance = max(max(rgb.r,rgb.g),max(rgb.b,abs(first.a-second.a)));
    let match_weight = select(select(0.0,1.0,distance>params.amount),
        clamp((distance-params.amount)/max(params.softness,1e-8),0.0,1.0),
        params.softness>0.0);
    out=select(first*match_weight,vec4<f32>(vec3<f32>(first.a*match_weight),first.a),params.mode==15u);
  } else {
    var amount=second.a;
    if params.mode==10u { amount=1.0-amount; }
    if params.mode==11u || params.mode==12u {
      amount=second.r*0.2126+second.g*0.7152+second.b*0.0722;
      if params.mode==12u { amount=1.0-amount; }
    }
    amount=clamp(amount,0.0,1.0);
    out=first*amount;
  }
  textureStore(destination,p,quantize_pixel(out));
}
"#;

// Separate kernel and layout: ordinary binary graph operations retain their
// original shader source, binding ABI and pipeline for exact compatibility.
const MASKED_ADJUSTMENT_WGSL: &str = r#"
struct Params { width:u32, height:u32, depth:u32, mode:u32, amount:f32, softness:f32 }
@group(0) @binding(0) var adjusted:texture_2d<f32>;
@group(0) @binding(1) var destination:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
@group(0) @binding(3) var original:texture_2d<f32>;
@group(0) @binding(4) var coverage:texture_2d<f32>;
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
fn main(@builtin(global_invocation_id) id:vec3<u32>) {
  if id.x>=params.width || id.y>=params.height { return; }
  let p=vec2<i32>(id.xy);
  let a=textureLoad(original,p,0);
  let w=clamp(textureLoad(coverage,p,0).a*params.amount,0.0,1.0);
  if w==0.0 { textureStore(destination,p,a); return; }
  let b=textureLoad(adjusted,p,0);
  if w==1.0 { textureStore(destination,p,b); return; }
  // Linear interpolation of every premultiplied channel, including alpha.
  textureStore(destination,p,quantize_pixel(mix(a,b,w)));
}
"#;

static PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static MASKED_ADJUSTMENT_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();


fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-graph-ops", &message.to_string())
}

fn pipeline(context: &GpuContext, masked_adjustment: bool) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = (if masked_adjustment { &MASKED_ADJUSTMENT_PIPELINE } else { &PIPELINE })
        .get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_GRAPH_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_GRAPH_ERROR", "shared pipeline lock poisoned"))?;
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
    let mut entries = vec![
                texture(0),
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
                        min_binding_size: std::num::NonZeroU64::new(24),
                    },
                    count: None,
                },
                texture(3),
    ];
    if masked_adjustment { entries.push(texture(4)); }
    let layout = context.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("resident graph operations ABI"),
        entries: &entries,
    });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resident graph operations pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resident graph operations"),
            source: wgpu::ShaderSource::Wgsl((if masked_adjustment { MASKED_ADJUSTMENT_WGSL } else { GRAPH_OPS_WGSL }).into()),
        });
    let created = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("resident graph operations"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(created);
    *cache = Some(created.clone());
    Ok(created)
}

/// Composite two same-sized resident color frames using the render blend modes.
pub fn composite(
    backdrop: &GpuFrame,
    source: &GpuFrame,
    mode: &str,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let mode_id = match mode {
        "normal" => 0,
        "multiply" => 1,
        "screen" => 2,
        "overlay" => 3,
        "add" => 4,
        "subtract" => 5,
        "difference" => 6,
        "darken" => 7,
        "lighten" => 8,
        "soft-light" => 6500,
        "hard-light" => 6501,
        "color-dodge" => 6502,
        "color-burn" => 6503,
        "exclusion" => 6504,
        _ => return Err(fail("INVALID_VALUE", "unsupported composite mode")),
    };
    dispatch(
        source,
        backdrop,
        (mode_id, 0., 0.),
        depth,
        hdr,
        cancelled,
        backdrop.time(),
    )
}

/// Apply alpha or luma matte coverage from `matte_frame` to `source`.
pub fn matte(
    source: &GpuFrame,
    matte_frame: &GpuFrame,
    mode: &str,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let mode_id = match mode {
        "alpha" => 9,
        "alpha-inverted" => 10,
        "luma" => 11,
        "luma-inverted" => 12,
        _ => return Err(fail("INVALID_VALUE", "unsupported matte mode")),
    };
    dispatch(
        source,
        matte_frame,
        (mode_id, 0., 0.),
        depth,
        hdr,
        cancelled,
        source.time(),
    )
}

pub(crate) fn difference_matte(
    source: &GpuFrame,
    reference: &GpuFrame,
    settings: crate::node_graph::DifferenceMatteSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if source.time() != reference.time() || !settings.valid() {
        return Err(fail(
            "INVALID_VALUE",
            "difference matte inputs must share a time and valid controls",
        ));
    }
    if settings.view == crate::node_graph::DifferenceMatteView::Source {
        return Ok(source.clone());
    }
    let mode = if settings.view == crate::node_graph::DifferenceMatteView::Matte {
        15
    } else {
        14
    };
    dispatch(
        source,
        reference,
        (mode, settings.tolerance * 0.01, settings.softness * 0.01),
        source.depth(),
        source.hdr(),
        cancelled,
        source.time(),
    )
}

pub(crate) fn gradient_wipe(
    source: &GpuFrame,
    guide: &GpuFrame,
    controls: crate::node_graph::GradientWipeSettings,

    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if source.time() != guide.time() || !controls.valid() {
        return Err(fail(
            "INVALID_VALUE",
            "gradient wipe inputs must share a time and valid controls",
        ));
    }
    if controls.completion == 0.0 {
        return Ok(source.clone());
    }
    dispatch(
        source,
        guide,
        (
            if controls.invert { 17 } else { 16 },
            controls.completion * 0.01,
            controls.softness * 0.01,
        ),
        source.depth(),
        source.hdr(),
        cancelled,
        source.time(),
    )
}

pub(crate) fn displacement_map(
    source: &GpuFrame,
    guide: &GpuFrame,
    controls: crate::node_graph::DisplacementMapSettings,
    preview_scale: [f64; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if source.time() != guide.time() || !controls.valid() {
        return Err(fail(
            "INVALID_VALUE",
            "displacement inputs must share a time and valid controls",
        ));
    }
    let mode = 18
        + u32::from(controls.x_channel)
        + 11 * u32::from(controls.y_channel)
        + 121 * u32::from(controls.wrap);
    dispatch(
        source,
        guide,
        (
            mode,
            controls.max_x * preview_scale[0] as f32,
            controls.max_y * preview_scale[1] as f32,
        ),
        source.depth(),
        source.hdr(),
        cancelled,
        source.time(),
    )
}

pub(crate) fn color_link(
    source: &GpuFrame,
    guide: &GpuFrame,
    settings: crate::node_graph::ColorLinkSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !settings.valid() || source.time() != guide.time() {
        return Err(fail(
            "INVALID_VALUE",
            "Color Link requires same-time inputs and valid controls",
        ));
    }
    if settings.opacity == 0.0 {
        return Ok(source.clone());
    }
    let tile_grid = [guide.width().div_ceil(32), guide.height().div_ceil(32)];
    let tiles = dispatch_at_extent(
        guide,
        guide,
        (6040, 0.0, 0.0),
        (32, true),
        tile_grid,
        cancelled,
        guide.time(),
    )?;
    let sample = dispatch_at_extent(
        &tiles,
        &tiles,
        (6041, 0.0, 0.0),
        (32, true),
        [1, 1],
        cancelled,
        guide.time(),
    )?;
    dispatch_at_extent(
        source,
        &sample,
        (
            6042 + u32::from(settings.blend),
            settings.opacity * 0.01,
            f32::from(u8::from(source.hdr())),
        ),
        (source.depth(), source.hdr()),
        [source.width(), source.height()],
        cancelled,
        source.time(),
    )
}

pub(crate) fn environment_map(
    source: &GpuFrame,
    map: &GpuFrame,
    settings: crate::node_graph::EnvironmentMapSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !settings.valid() || source.time() != map.time() {
        return Err(fail(
            "INVALID_VALUE",
            "Environment Map inputs must share a time and valid controls",
        ));
    }
    if settings.mapping == 2 && (map.width() < 3 || map.height() < 4) {
        return Ok(source.clone());
    }
    dispatch(
        source,
        map,
        (
            6020 + u32::from(settings.mapping) + 3 * u32::from(settings.filter),
            settings.height,
            settings.pan.to_radians(),
        ),
        source.depth(),
        source.hdr(),
        cancelled,
        source.time(),
    )
}

pub(crate) fn texturize(
    source: &GpuFrame,
    guide: &GpuFrame,
    settings: crate::node_graph::TexturizeSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !settings.valid() || source.time() != guide.time() {
        return Err(fail(
            "INVALID_VALUE",
            "Texturize inputs must share a time and valid controls",
        ));
    }
    if settings.contrast == 0.0 {
        return Ok(source.clone());
    }
    dispatch(
        source,
        guide,
        (6000, settings.contrast, settings.direction.to_radians()),
        source.depth(),
        source.hdr(),
        cancelled,
        source.time(),
    )
}

pub(crate) fn vector_blur(
    primary: &GpuFrame,
    guide: &GpuFrame,
    settings: crate::node_graph::VectorBlurSettings,
    preview_scale: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if settings.amount == 0.0 {
        return Ok(primary.clone());
    }
    let step = (f64::from(settings.softness) * preview_scale)
        .round()
        .clamp(0.0, 7.0) as u32;
    let mode = 5622 + u32::from(settings.mode) + 5 * u32::from(settings.channel) + 40 * step;
    dispatch(
        primary,
        guide,
        (
            mode,
            settings.amount * preview_scale as f32,
            settings.angle.to_radians(),
        ),
        primary.depth(),
        primary.hdr(),
        cancelled,
        primary.time(),
    )
}

pub(crate) fn compound_blur(
    primary: &GpuFrame,
    guide: &GpuFrame,
    settings: crate::node_graph::CompoundBlurSettings,
    axis_scale: [f64; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if settings.radius == 0.0 {
        return Ok(primary.clone());
    }
    let mode = 5618 + 2 * u32::from(settings.invert);
    let intermediate = dispatch(
        primary,
        guide,
        (mode, settings.radius * axis_scale[0] as f32, 0.0),
        32,
        primary.hdr(),
        cancelled,
        primary.time(),
    )?;
    dispatch(
        &intermediate,
        guide,
        (mode + 1, settings.radius * axis_scale[1] as f32, 0.0),
        primary.depth(),
        primary.hdr(),
        cancelled,
        primary.time(),
    )
}

pub(crate) fn stereo_views(
    left: &GpuFrame,
    right: &GpuFrame,
    settings: crate::node_graph::StereoViewsSettings,
    scale: [f64; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let mode = 5600 + u32::from(settings.view) + 9 * u32::from(settings.swap);
    dispatch(
        left,
        right,
        (
            mode,
            settings.convergence * scale[0] as f32,
            settings.vertical * scale[1] as f32,
        ),
        left.depth(),
        left.hdr(),
        cancelled,
        left.time(),
    )
}

pub(crate) fn calculations(
    primary: &GpuFrame,
    other: Option<&GpuFrame>,
    settings: crate::node_graph::CalculationsSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let flags = u32::from(settings.invert_input)
        | (u32::from(settings.invert_secondary) << 1)
        | (u32::from(settings.preserve_transparency) << 2)
        | (u32::from(other.is_some()) << 3);
    let mode = 416
        + u32::from(settings.input_channel)
        + 6 * u32::from(settings.secondary_channel)
        + 36 * u32::from(settings.blend)
        + 324 * flags;
    dispatch(
        primary,
        other.unwrap_or(primary),
        (mode, settings.secondary_opacity / 100.0, 0.0),
        primary.depth(),
        primary.hdr(),
        cancelled,
        primary.time(),
    )
}

pub(crate) fn compound_arithmetic(
    primary: &GpuFrame,
    other: &GpuFrame,
    settings: crate::node_graph::CompoundArithmeticSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let mode = 281
        + u32::from(settings.operator)
        + 15 * u32::from(settings.channels)
        + 45 * u32::from(settings.overflow);
    dispatch(
        primary,
        other,
        (mode, settings.original / 100.0, 0.0),
        primary.depth(),
        primary.hdr(),
        cancelled,
        primary.time(),
    )
}

pub(crate) fn blend_image(
    primary: &GpuFrame,
    other: &GpuFrame,
    settings: crate::node_graph::BlendImageSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    dispatch(
        primary,
        other,
        (
            276 + u32::from(settings.mode),
            settings.original / 100.0,
            0.0,
        ),
        primary.depth(),
        primary.hdr(),
        cancelled,
        primary.time(),
    )
}

pub(crate) fn echo_sample(
    previous: Option<&GpuFrame>,
    sample: &GpuFrame,
    (operator, weight, last): (u8, f32, bool),
    (depth, hdr, time): (u8, bool, crate::document::Time),
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let stage = match (previous.is_some(), last) {
        (false, false) => 2.0,
        (false, true) => 1.0,
        (true, false) => 0.0,
        (true, true) => -1.0,
    };
    dispatch(
        previous.unwrap_or(sample),
        sample,
        (269 + u32::from(operator), weight, stage),
        if last { depth } else { 32 },
        hdr,
        cancelled,
        time,
    )
}

pub(crate) fn time_difference(
    current: &GpuFrame,
    reference: &GpuFrame,
    controls: crate::node_graph::TimeDifferenceSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !controls.valid() {
        return Err(fail("INVALID_VALUE", "invalid Time Difference controls"));
    }
    dispatch(
        current,
        reference,
        (
            260 + u32::from(controls.alpha),
            1.0 + controls.contrast / 25.0,
            f32::from(u8::from(controls.absolute)),
        ),
        current.depth(),
        current.hdr(),
        cancelled,
        current.time(),
    )
}

pub(crate) fn mix_adjustment(
    original: &GpuFrame,
    adjusted: &GpuFrame,
    opacity: f32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    dispatch(
        adjusted,
        original,
        (13, opacity, 0.),
        original.depth(),
        original.hdr(),
        cancelled,
        original.time(),
    )
}

pub(crate) fn mix_masked_adjustment(
    original: &GpuFrame,
    adjusted: &GpuFrame,
    coverage: &GpuFrame,
    opacity: f32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let extent = [original.width(), original.height()];
    if extent != [adjusted.width(), adjusted.height()]
        || extent != [coverage.width(), coverage.height()]
        || !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(fail("INVALID_IMAGE", "masked adjustment extents or opacity are invalid"));
    }
    dispatch_at_extent_with_coverage(
        adjusted, original, (13, opacity, 0.), (original.depth(), original.hdr()),
        extent, cancelled, original.time(), Some(coverage),
    )
}

fn dispatch(
    foreground: &GpuFrame,
    secondary: &GpuFrame,
    (mode, amount, softness): (u32, f32, f32),
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
    time: crate::document::Time,
) -> Result<GpuFrame> {
    let extent = [foreground.width(), foreground.height()];
    if extent != [secondary.width(), secondary.height()] {
        return Err(fail(
            "INVALID_IMAGE",
            "graph operation inputs must be same-sized color frames",
        ));
    }
    dispatch_at_extent(
        foreground,
        secondary,
        (mode, amount, softness),
        (depth, hdr),
        extent,
        cancelled,
        time,
    )
}

fn dispatch_at_extent(
    foreground: &GpuFrame,
    secondary: &GpuFrame,
    settings: (u32, f32, f32),
    precision: (u8, bool),
    extent: [u32; 2],
    cancelled: &dyn Fn() -> bool,
    time: crate::document::Time,
) -> Result<GpuFrame> {
    dispatch_at_extent_with_coverage(foreground, secondary, settings, precision, extent, cancelled, time, None)
}

#[allow(clippy::too_many_arguments)]
fn dispatch_at_extent_with_coverage(
    foreground: &GpuFrame,
    secondary: &GpuFrame,
    (mode, amount, softness): (u32, f32, f32),
    (depth, hdr): (u8, bool),
    [width, height]: [u32; 2],
    cancelled: &dyn Fn() -> bool,
    time: crate::document::Time,
    coverage: Option<&GpuFrame>,
) -> Result<GpuFrame> {
    if !foreground.role().is_color() || !secondary.role().is_color() {
        return Err(fail(
            "INVALID_IMAGE",
            "graph operation inputs must be color frames",
        ));
    }
    if !matches!(depth, 8 | 16 | 32)
        || (width as u64)
            .checked_mul(height as u64)
            .and_then(|pixels| pixels.checked_mul(16))
            .is_none_or(|bytes| bytes > MAX_FRAME_BYTES)
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "invalid graph operation frame size or depth",
        ));
    }
    let context = foreground.context();
    let other_context = secondary.context();
    if !Arc::ptr_eq(&context, &other_context) {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "frames belong to different GPU devices",
        ));
    }
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    if coverage.is_some_and(|mask| !mask.role().is_color()
        || !Arc::ptr_eq(&context, &mask.context())
        || [mask.width(), mask.height()] != [width,height]) {
        return Err(fail("INVALID_IMAGE", "masked adjustment coverage frame mismatch"));
    }
    let pipeline = pipeline(&context, coverage.is_some())?;
    let output = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "resident graph operation output",
    ));
    let uniform = [
        width,
        height,
        depth as u32,
        mode,
        amount.to_bits(),
        softness.to_bits(),
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let uniform_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("resident graph operation parameters"),
            contents: &uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let foreground_view = foreground.texture().create_view(&Default::default());
    let secondary_view = secondary.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let coverage_view = coverage.map(|mask| mask.texture().create_view(&Default::default()));
    let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&foreground_view),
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
                    resource: wgpu::BindingResource::TextureView(&secondary_view),
                },
    ];
    if let Some(view) = coverage_view.as_ref() {
        entries.push(wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(view) });
    }
    let bind_group = context.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("resident graph operation"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("resident graph operation"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes(&if coverage.is_some() { "graph-op/masked-adjustment".to_owned() } else { format!("graph-op/{mode}") });
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("resident graph operation"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    context.queue.submit([encoder.finish()]);
    DISPATCH_REPORTS.with(|values| {
        let mut values = values.borrow_mut();
        if values.len() < 128 {
            values.push(GraphOpDispatchReport {
                width,
                height,
                mode,
            });
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Time, render::Image};

    #[test]
    fn masked_adjustment_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(MASKED_ADJUSTMENT_WGSL).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        ).validate(&module).unwrap();
    }

    #[test]
    fn resident_graph_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(GRAPH_OPS_WGSL)
            .unwrap_or_else(|failure| panic!("WGSL parse failed: {failure}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|failure| panic!("WGSL validation failed: {failure}"));
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn masked_adjustment_preserves_premultiplied_rgba_and_exact_endpoints() {
        let time = Time::new(0,1).unwrap();
        let image = |pixels| Image { role: ImageRole::Color, width:3, height:1, time,pixels };
        let a = image(vec![[0.1,0.2,0.3,0.5];3]);
        let b = image(vec![[0.6,0.1,0.,0.8];3]);
        let m = image(vec![[0.;4],[0.5;4],[1.;4]]);
        let gpu = |img| GpuFrame::upload_image(img,32,true).unwrap();
        let actual = mix_masked_adjustment(&gpu(&a),&gpu(&b),&gpu(&m),1.,&||false)
            .unwrap().readback_image().unwrap();
        assert_eq!(actual.pixels[0],a.pixels[0]);
        assert_eq!(actual.pixels[2],b.pixels[2]);
        for (index,expected) in [0.35,0.15,0.15,0.65].into_iter().enumerate() {
            assert!((actual.pixels[1][index]-expected).abs()<1e-6);
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn resident_composite_and_mattes_match_cpu_oracles() {
        let time = Time::new(1, 24).unwrap();
        let backdrop = Image {
            role: ImageRole::Color,
            width: 2,
            height: 1,
            time,
            pixels: vec![[0.12, 0.04, 0.0, 0.4], [0.0, 0.2, 0.05, 0.5]],
        };
        let source = Image {
            role: ImageRole::Color,
            width: 2,
            height: 1,
            time,
            pixels: vec![[0.08, 0.0, 0.02, 0.2], [0.1, 0.05, 0.0, 0.25]],
        };
        let mask = Image {
            role: ImageRole::Color,
            width: 2,
            height: 1,
            time,
            pixels: vec![[0.1, 0.2, 0.0, 0.25], [0.0, 0.5, 0.0, 0.75]],
        };
        let backdrop_gpu = GpuFrame::upload_image(&backdrop, 32, true).unwrap();
        let source_gpu = GpuFrame::upload_image(&source, 32, true).unwrap();
        let mask_gpu = GpuFrame::upload_image(&mask, 32, true).unwrap();

        for mode in ["normal", "multiply", "screen", "overlay", "add", "subtract"] {
            let actual = composite(&backdrop_gpu, &source_gpu, mode, 32, true, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            let mut expected = backdrop.pixels.clone();
            for (dst, src) in expected.iter_mut().zip(source.pixels.iter().copied()) {
                crate::render::blend_pixel(dst, src, mode);
            }
            for (actual, expected) in actual.pixels.iter().zip(expected) {
                for (actual, expected) in actual.iter().zip(expected) {
                    assert!(
                        (actual - expected).abs() < 2e-5,
                        "{mode}: {actual} != {expected}"
                    );
                }
            }
        }

        for (mode, invert, luma) in [
            ("alpha", false, false),
            ("alpha-inverted", true, false),
            ("luma", false, true),
            ("luma-inverted", true, true),
        ] {
            let actual = matte(&source_gpu, &mask_gpu, mode, 32, true, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            for (index, (actual, source_pixel)) in
                actual.pixels.iter().zip(source.pixels.iter()).enumerate()
            {
                let mask_pixel = mask.pixels[index];
                let mut amount = if luma {
                    mask_pixel[0] * 0.2126 + mask_pixel[1] * 0.7152 + mask_pixel[2] * 0.0722
                } else {
                    mask_pixel[3]
                };
                if invert {
                    amount = 1.0 - amount;
                }
                amount = amount.clamp(0.0, 1.0);
                for channel in 0..4 {
                    assert!((actual[channel] - source_pixel[channel] * amount).abs() < 2e-5);
                }
            }
        }
    }
}
