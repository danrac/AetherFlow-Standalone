//! Deterministic artist-controlled map derivation, not material reconstruction.
use crate::{
    error,
    render::{Image, ImageRole},
    Result,
};
use serde::{Deserialize, Serialize};
pub const RELIEF_FEATURE: &str = "texture-maps-multiscale-relief.v1";
/// Artist-guided relief estimate, not a measured inverse of illumination.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct Relief {
    /// Broad illumination neighborhood as percent of the shorter image axis.
    pub radius_percent: f64,
    /// 0 = retain brightness structure; 1 = remove smooth local illumination.
    pub illumination_reduction: f64,
}
impl Default for Relief { fn default() -> Self { Self { radius_percent: 12., illumination_reduction: 0.85 } } }
impl Relief { pub fn valid(&self)->bool { (1.0..=25.0).contains(&self.radius_percent) && (0.0..=1.0).contains(&self.illumination_reduction) } }
pub const PORTS: [&str; 5] = ["Normal", "Roughness", "Metallic", "Height", "Occlusion"];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub normal_strength: f64,
    pub roughness: f64,
    pub variation: f64,
    pub height: f64,
    pub metallic: f64,
    pub occlusion: f64,
    pub invert: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            normal_strength: 2.,
            roughness: 0.5,
            variation: 0.3,
            height: 0.6,
            metallic: 0.,
            occlusion: 0.5,
            invert: false,
            relief: None,
        }
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        [
            self.roughness,
            self.variation,
            self.height,
            self.metallic,
            self.occlusion,
        ]
        .iter()
        .all(|v| v.is_finite() && (0. ..=1.).contains(v))
            && self.normal_strength.is_finite()
            && (0. ..=8.).contains(&self.normal_strength)
            && self.relief.as_ref().is_none_or(Relief::valid)
    }
}
pub fn derive(input: &Image, s: &Settings, port: &str) -> Result<Image> {
    if input.pixels.len() > crate::document::MAX_PIXELS
        || input.pixels.iter().flatten().any(|v| !v.is_finite())
        || !s.valid()
        || !PORTS.contains(&port)
        || !input.role.is_color()
        || input.width < 2
        || input.height < 2
        || input.pixels.len() != input.width as usize * input.height as usize
    {
        return Err(error(
            "INVALID_VALUE",
            "texture maps",
            "Requires a color image at least 2×2, a valid map port and bounded settings",
        ));
    }
    if let Some(relief)=&s.relief { return derive_relief(input,s,relief,port); }
    let (w, h) = (input.width as usize, input.height as usize);
    let luminance: Vec<f64> = input
        .pixels
        .iter()
        .map(|p| {
            let a = p[3] as f64;
            if a <= 0. {
                return 0.;
            }
            let y = (p[0] as f64 * 0.2126 + p[1] as f64 * 0.7152 + p[2] as f64 * 0.0722) / a;
            let y = y.clamp(0., 1.);
            if s.invert {
                1. - y
            } else {
                y
            }
        })
        .collect();
    let height: Vec<f64> = luminance
        .iter()
        .map(|y| (0.5 + (y - 0.5) * (0.25 + s.height * 1.75)).clamp(0., 1.))
        .collect();
    let get = |x: usize, y: usize| height[y * w + x];
    let role = match port {
        "Normal" => ImageRole::Normal,
        "Roughness" => ImageRole::Roughness,
        "Metallic" => ImageRole::Metallic,
        "Height" => ImageRole::Height,
        _ => ImageRole::Occlusion,
    };
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let rgb = match role {
                ImageRole::Normal => {
                    let xl = x.saturating_sub(1);
                    let xr = (x + 1).min(w - 1);
                    let yt = y.saturating_sub(1);
                    let yb = (y + 1).min(h - 1);
                    let nx = -(get(xr, y) - get(xl, y)) / (xr - xl) as f64 * s.normal_strength;
                    let ny = (get(x, yb) - get(x, yt)) / (yb - yt) as f64 * s.normal_strength;
                    let len = (nx * nx + ny * ny + 1.).sqrt();
                    [0.5 + 0.5 * nx / len, 0.5 + 0.5 * ny / len, 0.5 + 0.5 / len]
                }
                ImageRole::Roughness => {
                    [(s.roughness + (0.5 - luminance[i]) * s.variation).clamp(0., 1.); 3]
                }
                ImageRole::Metallic => [s.metallic; 3],
                ImageRole::Height => [height[i]; 3],
                _ => {
                    let mut sum = 0.;
                    let mut count = 0.;
                    for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                        for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            sum += get(xx, yy);
                            count += 1.;
                        }
                    }
                    [(1. - (sum / count - height[i]).max(0.) * s.occlusion * 8.).clamp(0., 1.); 3]
                }
            };
            pixels.push([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.]);
        }
    }
    Ok(Image {
        role,
        width: input.width,
        height: input.height,
        time: input.time,
        pixels,
    })
}

/// Shared fixed, symmetric kernel. Alpha gaps never generate artificial dark relief.
const KERNEL: [(i32,i32,f32);9] = [(0,0,4.),(-1,0,2.),(1,0,2.),(0,-1,2.),(0,1,2.),(-1,-1,1.),(-1,1,1.),(1,-1,1.),(1,1,1.)];
pub(crate) fn relief_radii(w:u32,h:u32,r:&Relief)->(i32,i32) {
    let broad=((w.min(h) as f32*r.radius_percent as f32*0.01).round() as i32).max(2);
    ((broad/4).max(1),broad)
}
/// A neutral height is 0.5; normals and cavity are derived from the same
/// centered shape estimate independently of the artist's height-output gain.
fn derive_relief(input:&Image,s:&Settings,r:&Relief,port:&str)->Result<Image>{
    let (w,h)=(input.width as usize,input.height as usize);
    // 4K intermediate 12 bytes/pixel. Match the resident GPU admission bound.
    if w*h>16*1024*1024{return Err(error("LIMIT_EXCEEDED","texture maps","Multi-scale Relief supports at most 16,777,216 pixels"));}
    let (fine,broad)=relief_radii(input.width,input.height,r);
    let reduction=r.illumination_reduction as f32;
    let mut luma=Vec::with_capacity(w*h);
    for p in &input.pixels { let valid=p[3]>1.0e-5; let y=if valid{((p[0]*0.2126+p[1]*0.7152+p[2]*0.0722)/p[3]).clamp(0.,1.)}else{0.5}; luma.push([y,(y.max(0.015)).ln(),if valid{1.}else{0.}]); }
    let index=|x:i32,y:i32|y.clamp(0,h as i32-1) as usize*w+x.clamp(0,w as i32-1) as usize;
    let local=|x:i32,y:i32,rad:i32,center:f32| {let mut sum=0.;let mut weight=0.;for(dx,dy,k)in KERNEL{let p=luma[index(x+dx*rad,y+dy*rad)];let a=k*p[2];sum+=(center+(p[1]-center).clamp(-0.65,0.65))*a;weight+=a;}if weight>0.{sum/weight}else{center}};
    let mut shape=Vec::with_capacity(w*h);
    for y in 0..h as i32{for x in 0..w as i32{let p=luma[index(x,y)];if p[2]==0.{shape.push([0.,0.,0.]);continue}let small=local(x,y,fine,p[1]);let wide=local(x,y,broad,p[1]);let detail=p[1]-small;let mids=small-wide;let centered=((1.-reduction)*(p[0]-0.5)+reduction*(0.45*mids+0.30*detail)).clamp(-0.5,0.5);let activity=(detail.abs()*1.8+mids.abs()*0.35).clamp(0.,1.);shape.push([if s.invert{-centered}else{centered},activity,1.]);}}
    drop(luma);
    let role=match port{"Normal"=>ImageRole::Normal,"Roughness"=>ImageRole::Roughness,"Metallic"=>ImageRole::Metallic,"Height"=>ImageRole::Height,_=>ImageRole::Occlusion};
    let mut pixels=Vec::with_capacity(w*h);
    let slope_gain=s.normal_strength as f32*input.width.min(input.height) as f32/256.;
    for y in 0..h as i32{for x in 0..w as i32{let v=shape[index(x,y)];let current=v[0];let sample=|a,b|{let p=shape[index(a,b)];if p[2]>0.{p[0]}else{current}};
        let rgb=match role{
            ImageRole::Normal=>{let dx=(x+1).min(w as i32-1)-(x-1).max(0);let dy=(y+1).min(h as i32-1)-(y-1).max(0);let nx=-(sample(x+1,y)-sample(x-1,y))/dx as f32*slope_gain;let ny=(sample(x,y+1)-sample(x,y-1))/dy as f32*slope_gain;let len=(nx*nx+ny*ny+1.).sqrt();if v[2]>0.{[0.5+0.5*nx/len,0.5+0.5*ny/len,0.5+0.5/len]}else{[0.5,0.5,1.]}},
            ImageRole::Roughness=>[(s.roughness as f32+s.variation as f32*v[1]).clamp(0.,1.);3],
            ImageRole::Metallic=>[s.metallic as f32;3],
            ImageRole::Height=>[(0.5+current*2.*s.height as f32).clamp(0.,1.);3],
            _=>{let cavity=|rad|{let avg=(sample(x-rad,y)+sample(x+rad,y)+sample(x,y-rad)+sample(x,y+rad))*0.25;(avg-current).max(0.)};[if v[2]>0.{(1.-s.occlusion as f32*(3.*cavity(fine)+1.5*cavity(broad))).clamp(0.,1.)}else{1.};3]},
        };pixels.push([rgb[0],rgb[1],rgb[2],1.]);
    }}
    Ok(Image{role,width:input.width,height:input.height,time:input.time,pixels})
}
