struct ParticleInstance {
    center_radius: vec4<f32>, // center x/y, half width/height in pixels
    rotation_opacity: vec4<f32>, // sin, cos, opacity, unused
    color: vec4<f32>, // linear RGB multiplier, unused alpha
    uv_rect: vec4<f32>, // left, top, right, bottom
    flags: vec4<u32>, // sprite layer; bit0 sprite, bit1 clip, bit2 legacy UV; clip x/y bounds
};
struct Header {
    width: u32, height: u32, count: u32, sprite_width: u32,
    sprite_height: u32, sprite_layers: u32, has_sprite: u32, source_alpha_mask: u32,
};
@group(0) @binding(0) var<storage, read> instances: array<ParticleInstance>;
@group(0) @binding(1) var sprites: texture_2d_array<f32>;
@group(0) @binding(2) var<uniform> header: Header;
@group(0) @binding(3) var source_alpha: texture_2d<f32>;
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) instance_index: u32,
};
@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, @builtin(instance_index) instance_index: u32) -> VertexOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0,-1.0), vec2<f32>(1.0,-1.0), vec2<f32>(-1.0,1.0),
        vec2<f32>(-1.0,1.0), vec2<f32>(1.0,-1.0), vec2<f32>(1.0,1.0));
    let inst = instances[instance_index];
    let corner = corners[vertex_index];
    let uses_sprite = (inst.flags.y & 1u) != 0u;
    let clip_bounds = (inst.flags.y & 2u) != 0u;
    // For clipped sprites, 0.5px expansion covers every pixel center admitted
    // by the CPU f64 UV test despite f32 center/radius rounding. The fragment
    // clip below restores the exact accepted integer interval.
    let fringe = select(0.5, 0.0, uses_sprite && !clip_bounds);
    let local = corner * (inst.center_radius.zw + vec2<f32>(fringe));
    let sin_a = inst.rotation_opacity.x;
    let cos_a = inst.rotation_opacity.y;
    let rotated = vec2<f32>(cos_a * local.x - sin_a * local.y, sin_a * local.x + cos_a * local.y);
    let pixel = inst.center_radius.xy + rotated;
    var out: VertexOut;
    out.position = vec4<f32>(pixel.x * (2.0 / f32(header.width)) - 1.0,
                             1.0 - pixel.y * (2.0 / f32(header.height)), 0.0, 1.0);
    var uv_t = corner * 0.5 + vec2<f32>(0.5);
    if clip_bounds {
        // The expanded quad adds raster coverage only. Extrapolate UVs so the
        // original full sprite still maps to the original unexpanded extent.
        uv_t = corner * (inst.center_radius.zw + vec2<f32>(fringe)) /
            (2.0 * inst.center_radius.zw) + vec2<f32>(0.5);
    }
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, uv_t);
    out.instance_index = instance_index;
    return out;
}
fn sprite_load(x:i32,y:i32,layer:i32)->vec4<f32>{
    let xx=clamp(x,0,i32(header.sprite_width)-1);let yy=clamp(y,0,i32(header.sprite_height)-1);
    return textureLoad(sprites,vec2<i32>(xx,yy),layer,0);
}
fn sample_sprite(uv:vec2<f32>,layer:i32)->vec4<f32>{
    let pixel=clamp(uv*vec2<f32>(f32(header.sprite_width),f32(header.sprite_height))-vec2<f32>(0.5),vec2<f32>(0.0),vec2<f32>(f32(header.sprite_width-1u),f32(header.sprite_height-1u)));
    let lo=vec2<i32>(floor(pixel));let hi=min(lo+vec2<i32>(1),vec2<i32>(i32(header.sprite_width)-1,i32(header.sprite_height)-1));let t=fract(pixel);
    let a=mix(sprite_load(lo.x,lo.y,layer),sprite_load(hi.x,lo.y,layer),t.x);
    let b=mix(sprite_load(lo.x,hi.y,layer),sprite_load(hi.x,hi.y,layer),t.x);
    return mix(a,b,t.y);
}
@fragment
fn fs_main(in:VertexOut)->@location(0) vec4<f32>{
    let inst=instances[in.instance_index];let opacity=clamp(inst.rotation_opacity.z,0.0,1.0);
    if (inst.flags.y & 2u) != 0u {
        let packed_x = inst.flags.z;
        let packed_y = inst.flags.w;
        let x = u32(floor(in.position.x));
        let y = u32(floor(in.position.y));
        let min_x = packed_x & 0xffffu;
        let max_x = packed_x >> 16u;
        let min_y = packed_y & 0xffffu;
        let max_y = packed_y >> 16u;
        if x < min_x || x > max_x || y < min_y || y > max_y { discard; }
    }
    var mask_alpha=1.0;
    if header.source_alpha_mask!=0u {
        mask_alpha=clamp(textureLoad(source_alpha,vec2<i32>(in.position.xy),0).a,0.0,1.0);
    }
    if (inst.flags.y & 1u)!=0u {
        var sprite_uv = in.uv;
        if (inst.flags.y & 2u) != 0u {
            let pixel_center = in.position.xy;
            let radius = inst.center_radius.zw;
            var uv_t: vec2<f32>;
            if (inst.flags.y & 4u) != 0u {
                // Match the CPU full-radius branch's operation order using
                // the fragment's pixel-center position, avoiding interpolator
                // precision loss across the expanded quad.
                uv_t = (pixel_center - (inst.center_radius.xy - radius)) / (2.0 * radius);
            } else {
                // Appearance-transformed sprites use delta, then add the
                // effective per-axis radius, before dividing.
                uv_t = ((pixel_center - inst.center_radius.xy) + radius) / (2.0 * radius);
            }
            sprite_uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, uv_t);
        }
        let sprite=sample_sprite(sprite_uv,i32(inst.flags.x));
        return vec4<f32>(sprite.rgb*inst.color.rgb*opacity*mask_alpha,sprite.a*opacity*mask_alpha);
    }
    let distance=length(in.position.xy-inst.center_radius.xy);
    let coverage=clamp(min(inst.center_radius.z,inst.center_radius.w)+0.5-distance,0.0,1.0)*opacity*mask_alpha;
    return vec4<f32>(coverage*inst.color.rgb,coverage);
}
