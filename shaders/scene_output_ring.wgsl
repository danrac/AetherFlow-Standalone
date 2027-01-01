// This helper reads only the rough traced-specular residual and its winner
// guides. The base RGB, opacity, direct shadows and other passes are not
// averaged. Native and storage-copy entry points share this exact kernel.
fn denoise_normal(encoded:u32)->vec3<f32> {
    let v=unpack2x16snorm(encoded);
    var n=vec3<f32>(v,1.0-abs(v.x)-abs(v.y));
    if n.z<0.0 {n=vec3<f32>((vec2<f32>(1.0)-abs(n.yx))*select(vec2<f32>(-1.0),vec2<f32>(1.0),n.xy>=vec2<f32>(0.0)),n.z);}
    return normalize(n);
}
fn spec_luma(rgb:vec3<f32>)->f32 {return dot(rgb,vec3<f32>(0.2126,0.7152,0.0722));}
// Symmetric linear diffusion of only diffuse GI. The fixed normalization is
// the sum of all 9×9 spatial weights, rounded UP (including the center).
// Each exchange A*(L_j-L_i) has the exact opposite at j; compatible guide
// weights are symmetric and <= 1. Thus per-pixel weights stay convex, and
// the aggregate residual energy per color channel is preserved. No HDR clip,
// no radiance-based rejection of rare physically bright samples, no blur of
// the direct/material/base output. Invalid guides exchange nothing.
fn guided_gi(index:u32,coord:vec2<u32>,center:vec4<u32>,original:vec4<f32>,residual:vec4<f32>)->vec4<f32>{
    let depth=bitcast<f32>(center.x);
    let normal=denoise_normal(center.y);
    let instance=center.w&65535u;
    let rough=f32(center.w>>16u)/65535.0;
    let base=original.xyz-residual.xyz;
    var exchange=vec3<f32>(0.0);
    for(var y=-4i;y<=4i;y+=1i){for(var x=-4i;x<=4i;x+=1i){
        if x==0i && y==0i {continue;}
        let q=vec2<i32>(coord)+vec2<i32>(x,y);
        if q.x<0i || q.y<0i || q.x>=i32(dimensions.width) || q.y>=i32(dimensions.height){continue;}
        let j=(u32(q.y)%dimensions.ring_rows)*dimensions.width+u32(q.x);
        let guide=reflection_guides[j];let neighbor=reflection_radiance[j];
        if neighbor.w>=0.0 || (guide.w&65535u)!=instance || guide.z!=center.z {continue;}
        let nd=bitcast<f32>(guide.x);
        let relative_depth=abs(depth-nd)/max(max(abs(depth),abs(nd)),1e-8);
        if relative_depth>0.018 {continue;}
        let nr=f32(guide.w>>16u)/65535.0;if abs(rough-nr)>0.12 {continue;}
        let normal_dot=dot(normal,denoise_normal(guide.y));if normal_dot<0.90 {continue;}
        // Direct/material output is a symmetric edge guide, not filtered.
        // A hard direct shadow or albedo boundary vetoes exchange without
        // restricting physically legitimate high GI on either side.
        let nb=source[j].xyz-neighbor.xyz;
        let scale=max(length(base),length(nb));
        let edge=1.0-smoothstep(0.02+0.10*scale,0.055+0.22*scale,length(base-nb));
        let geometric=pow(max(normal_dot,0.0),8.0)*max(0.0,1.0-relative_depth/0.018);
        let spatial=1.0/(1.0+0.14*f32(x*x+y*y));
        let weight=spatial*geometric*edge/34.082;
        exchange+=weight*(neighbor.xyz-residual.xyz);
    }}
    return vec4<f32>(original.xyz+exchange,original.a);
}
fn guided_reflection(index:u32,coord:vec2<u32>)->vec4<f32> {
    let original=source[index];
    if dimensions.denoise==0u {return original;}
    let center=reflection_guides[index];
    let instance=center.w&65535u;
    // Zero-instance means sharp, unlit, transmission, mixed AA coverage or
    // another ineligible pixel. Preserve these pixels bit-for-bit.
    if instance==0u {return original;}
    let depth=bitcast<f32>(center.x);
    let normal=denoise_normal(center.y);
    let rough=f32(center.w>>16u)/65535.0;
    let original_spec=reflection_radiance[index];
    if original_spec.w<0.0 {return guided_gi(index,coord,center,original,original_spec);}
    let luminance=spec_luma(original_spec.xyz);
    let radius=select(1i,2i,rough>=0.30);
    var total=vec3<f32>(0.0);
    var weight_sum=0.0;
    for(var y=-2i;y<=2i;y+=1i){
        for(var x=-2i;x<=2i;x+=1i){
            if abs(x)>radius || abs(y)>radius {continue;}
            let q=vec2<i32>(coord)+vec2<i32>(x,y);
            if q.x<0i || q.y<0i || q.x>=i32(dimensions.width) || q.y>=i32(dimensions.height) {continue;}
            let j=(u32(q.y)%dimensions.ring_rows)*dimensions.width+u32(q.x);
            let guide=reflection_guides[j];
            if (guide.w&65535u)!=instance || guide.z!=center.z {continue;}
            let neighbor_depth=bitcast<f32>(guide.x);
            let relative_depth=abs(depth-neighbor_depth)/max(abs(depth),1e-8);
            if relative_depth>0.018 {continue;}
            let neighbor_rough=f32(guide.w>>16u)/65535.0;
            if abs(rough-neighbor_rough)>0.08 {continue;}
            let normal_dot=dot(normal,denoise_normal(guide.y));
            if normal_dot<0.90 {continue;}
            let neighbor=reflection_radiance[j];
            let delta=spec_luma(neighbor.xyz)-luminance;
            // Variance-aware robust radiance weight; estimator variance is
            // computed from actual rough BRDF ray samples, not RGB image.
            // A small floor keeps zero-hit samples from locking-in speckles.
            let variance=max(original_spec.w+neighbor.w,0.000025);
            let radiance_weight=1.0/(1.0+delta*delta/(8.0*variance+0.0004));
            let spatial=1.0/(1.0+0.46*f32(x*x+y*y));
            let geometric=pow(max(normal_dot,0.0),8.0)*max(0.0,1.0-relative_depth/0.018);
            let weight=spatial*geometric*radiance_weight;
            total+=neighbor.xyz*weight;
            weight_sum+=weight;
        }
    }
    if weight_sum<=0.0 {return original;}
    let filtered=total/weight_sum;
    return vec4<f32>(original.rgb+(filtered-original_spec.xyz),original.a);
}

struct Dimensions {
    width: u32,
    height: u32,
    denoise: u32,
    ring_rows:u32,
    filter_y:u32,
    filter_rows:u32,
    _pad0:u32,
    _pad1:u32,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> dimensions: Dimensions;
@group(0) @binding(3) var<storage, read> reflection_radiance: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> reflection_guides: array<vec4<u32>>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= dimensions.width || id.y >= dimensions.filter_rows || id.y+dimensions.filter_y>=dimensions.height {
        return;
    }
    let coord=vec2<u32>(id.x,id.y+dimensions.filter_y);
    let index=(coord.y%dimensions.ring_rows)*dimensions.width+coord.x;
    textureStore(output,vec2<i32>(coord),guided_reflection(index,coord));
}
