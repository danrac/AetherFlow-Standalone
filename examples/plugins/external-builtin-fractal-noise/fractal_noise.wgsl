struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn rotate(point: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * point.x + s * point.y, c * point.y - s * point.x);
}

fn hash(cell: vec3<i32>, seed: u32) -> f32 {
    let xyz = bitcast<vec3<u32>>(cell);
    var h = seed ^ (xyz.x * 0x9e3779b1u) ^ (xyz.y * 0x85ebca77u) ^ (xyz.z * 0xc2b2ae3du);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) * (1.0 / 16777216.0);
}

fn spline_weights(f: f32) -> vec4<f32> {
    let squared = f * f;
    let cubed = squared * f;
    return 0.5 * vec4<f32>(
        -f + 2.0 * squared - cubed,
        2.0 - 5.0 * squared + 3.0 * cubed,
        f + 4.0 * squared - 3.0 * cubed,
        -squared + cubed);
}

fn soft_weights(f: f32) -> vec4<f32> {
    let r = 1.0 - f;
    return vec4<f32>(0.5 * r * r, 0.5 + r * f, 0.5 * f * f, 0.0);
}

fn noise(point: vec2<f32>, evolution: f32, seed: u32, basis: u32) -> f32 {
    // Bound integer conversion and leave headroom for neighbor taps.
    let xy = clamp(point, vec2<f32>(-10000000.0), vec2<f32>(10000000.0));
    let q = xy + vec2<f32>(select(0.0, 0.5, basis == 2u));
    let cell = vec3<i32>(vec2<i32>(floor(q)), i32(floor(evolution)));
    let z = fract(evolution);
    if basis == 0u {
        return mix(hash(cell, seed), hash(cell + vec3<i32>(0, 0, 1), seed), z);
    }
    let f = fract(q);
    var dx = vec4<f32>(1.0 - f.x, f.x, 0.0, 0.0);
    var dy = vec4<f32>(1.0 - f.y, f.y, 0.0, 0.0);
    var count = 2;
    var start = 0;
    if basis == 2u {
        dx = soft_weights(f.x);
        dy = soft_weights(f.y);
        count = 3;
        start = -1;
    } else if basis == 3u {
        dx = spline_weights(f.x);
        dy = spline_weights(f.y);
        count = 4;
        start = -1;
    }
    var result = 0.0;
    for (var y = 0; y < count; y += 1) {
        for (var x = 0; x < count; x += 1) {
            let corner = cell + vec3<i32>(start + x, start + y, 0);
            result += dx[x] * dy[y] * mix(
                hash(corner, seed), hash(corner + vec3<i32>(0, 0, 1), seed), z);
        }
    }
    return select(result, 0.5 + (result - 0.5) * 1.4246753, basis == 2u);
}

fn sample_octave(uv: vec2<f32>, evolution: f32, cycle: f32, z: f32, seed: u32, basis: u32) -> f32 {
    let a = noise(uv, evolution + z, seed, basis);
    if cycle == 0.0 {
        return a;
    }
    return mix(a, noise(uv, evolution - cycle + z, seed, basis), evolution / cycle);
}

fn shape(value: f32, kind: u32) -> f32 {
    let centered = 2.0 * value - 1.0;
    let ridge = max(0.0, 1.0 - abs(centered));
    switch kind {
        case 1u: { return max(0.0, 1.0 - centered * centered); }
        case 2u: { return ridge; }
        case 3u: { return ridge * ridge; }
        case 8u: {
            let narrow = min(1.0, abs(centered) / 0.12);
            return 1.0 - narrow * narrow;
        }
        default: { return value; }
    }
}

fn fractal_legacy(local: vec2<f32>, extent: vec2<f32>) -> f32 {
    let kind = u32(p(0u));
    let basis = u32(p(1u));
    let center = extent * 0.5;
    let offset = vec2<f32>(p(11u), p(12u));
    let sub_offset = vec2<f32>(p(18u), p(19u));
    let scales = select(vec2<f32>(p(9u), p(10u)), vec2<f32>(p(8u)), p(7u) == 1.0);
    let cell = max(vec2<f32>(1.0), scales * (2.0 / 3.0));
    let rotation = radians(p(6u));
    let sub_rotation = radians(p(17u));
    let complexity = p(14u);
    let influence = p(15u) * 0.01;
    let sub_scale = p(16u) * 0.01;
    let cycle = select(0.0, p(23u), p(22u) == 1.0);
    var evolution = p(21u) / 360.0;
    if p(31u) != 0.0 { evolution += (params.time_seconds * p(31u)) / 360.0; }
    if cycle != 0.0 {
        evolution -= floor(evolution / cycle) * cycle;
    }
    let seed = u32(p(24u));
    var weighted = 0.0;
    var total = 0.0;
    var peak = 0.0;
    var depth = 1.0;
    var amplitude = 1.0;
    for (var i = 0u; i < 20u && f32(i) < complexity && amplitude > 0.0; i += 1u) {
        let index = f32(i);
        let origin = center + offset * select(1.0, depth, p(13u) == 1.0)
            + sub_offset * select(index, 0.0, p(20u) == 1.0);
        var uv = rotate(rotate(local - origin, rotation) / cell, index * sub_rotation) / depth;
        let z = index * 7.31;
        if kind >= 4u && kind <= 6u {
            let a = sample_octave(uv * 0.5, evolution, cycle, z + 3.1, (seed + i) ^ 85u, basis) - 0.5;
            if kind == 5u {
                uv = rotate(uv, -3.0 * a);
            } else {
                let b = sample_octave(uv * 0.5, evolution, cycle, z + 5.7, (seed + i) ^ 170u, basis) - 0.5;
                uv += vec2<f32>(a, b) * 1.5 * select(1.0, 0.5 + index * 0.35, kind == 6u);
            }
        }
        let value = shape(sample_octave(uv, evolution, cycle, z, seed + i, basis), kind);
        let weight = amplitude * min(1.0, complexity - index);
        weighted += weight * value;
        total += weight;
        peak = max(peak, weight * value);
        depth = clamp(depth * sub_scale, 1e-10, 1e10);
        amplitude *= influence;
    }
    return select(weighted / max(total, 1e-6), peak, kind == 7u);
}


// The original 0..8 fractal evaluator is unchanged for non-tiled families.
// New families share actual octave noise, a bounded integer repeat lattice
// and explicit previous-octave feedback rather than cosmetic contrast modes.
fn wrap_cell(v:i32,period:i32)->i32 { return ((v%period)+period)%period; }
fn periodic_hash(cell:vec3<i32>,seed:u32,period:i32)->f32 {
    return hash(vec3<i32>(wrap_cell(cell.x,period),wrap_cell(cell.y,period),cell.z),seed);
}
fn periodic_noise(point:vec2<f32>,evolution:f32,seed:u32,basis:u32,period:i32)->f32 {
    // Wrap floating coordinates before lattice conversion. The z/evolution
    // coordinate is independent of the spatial seam.
    let r=f32(period);let q=point-floor(point/r)*r+vec2<f32>(select(0.0,0.5,basis==2u));
    let cell=vec3<i32>(vec2<i32>(floor(q)),i32(floor(evolution)));let z=fract(evolution);
    if basis==0u{return mix(periodic_hash(cell,seed,period),periodic_hash(cell+vec3<i32>(0,0,1),seed,period),z);}
    let f=fract(q);var dx=vec4<f32>(1.0-f.x,f.x,0.0,0.0);var dy=vec4<f32>(1.0-f.y,f.y,0.0,0.0);var count=2;var start=0;
    if basis==2u{dx=soft_weights(f.x);dy=soft_weights(f.y);count=3;start=-1;}else if basis==3u{dx=spline_weights(f.x);dy=spline_weights(f.y);count=4;start=-1;}
    var result=0.0;for(var y=0;y<count;y+=1){for(var x=0;x<count;x+=1){let corner=cell+vec3<i32>(start+x,start+y,0);result+=dx[x]*dy[y]*mix(periodic_hash(corner,seed,period),periodic_hash(corner+vec3<i32>(0,0,1),seed,period),z);}}
    return select(result,0.5+(result-0.5)*1.4246753,basis==2u);
}
fn family_sample(uv:vec2<f32>,evolution:f32,cycle:f32,z:f32,seed:u32,basis:u32,period:i32)->f32 {
    if period<=0{return sample_octave(uv,evolution,cycle,z,seed,basis);}
    let a=periodic_noise(uv,evolution+z,seed,basis,period);if cycle==0.0{return a;}
    return mix(a,periodic_noise(uv,evolution-cycle+z,seed,basis,period),evolution/cycle);
}
fn fractal_family(local:vec2<f32>,extent:vec2<f32>)->f32 {
    let kind=u32(p(0u));let basis=u32(p(1u));let tile=u32(p(28u));let tiled=tile>0u;
    let center=extent*0.5;let offset=vec2<f32>(p(11u),p(12u));let sub_offset=vec2<f32>(p(18u),p(19u));
    let scales=select(vec2<f32>(p(9u),p(10u)),vec2<f32>(p(8u)),p(7u)==1.0);let cell=max(vec2<f32>(1.0),scales*(2.0/3.0));
    let rotation=radians(p(6u));let sub_rotation=radians(p(17u));let complexity=select(p(14u),1.0,kind==9u);
    let influence=p(15u)*0.01;let sub_scale=p(16u)*0.01;let cycle=select(0.0,p(23u),p(22u)==1.0);
    var evolution=p(21u)/360.0;if p(31u)!=0.0{evolution+=(params.time_seconds*p(31u))/360.0;}if cycle!=0.0{evolution-=floor(evolution/cycle)*cycle;}
    let seed=u32(p(24u));var weighted=0.0;var total=0.0;var peak=0.0;var depth=1.0;var amplitude=1.0;var feedback=1.0;
    for(var i=0u;i<20u&&f32(i)<complexity&&amplitude>0.0;i+=1u){
        let index=f32(i);let origin=center+offset*select(1.0,depth,p(13u)==1.0)+sub_offset*select(index,0.0,p(20u)==1.0);
        var period=0;var uv=rotate(rotate(local-origin,rotation)/cell,index*sub_rotation)/depth;
        if tiled {
            // Each octave has an integer lattice period. Arbitrary rotation
            // and anisotropic legacy scales cannot preserve a rectangular seam;
            // in Tile mode the period itself is the physical frequency control.
            period=i32(clamp(round(f32(tile)/depth),1.0,4096.0));
            uv=(local-offset-sub_offset*index)/max(extent,vec2<f32>(1.0))*f32(period);
        }
        let z=index*7.31;
        if kind>=4u&&kind<=6u {
            // A periodic warp must itself repeat across the same domain. A
            // rotated absolute coordinate would break the seam, so Tile uses
            // a rotated periodic displacement vector rather than rotating UV.
            let warp_uv=select(uv*0.5,uv,tiled);
            let a=family_sample(warp_uv,evolution,cycle,z+3.1,(seed+i)^85u,basis,period)-0.5;
            let b=family_sample(warp_uv,evolution,cycle,z+5.7,(seed+i)^170u,basis,period)-0.5;
            if kind==5u {uv+=rotate(vec2<f32>(a,b),-3.0*a)*1.5;}
            else{uv+=vec2<f32>(a,b)*1.5*select(1.0,0.5+index*0.35,kind==6u);}
        }
        let n=clamp(family_sample(uv,evolution,cycle,z,seed+i,basis,period),0.0,1.0);
        var value=shape(n,kind);
        if kind==10u {let ridge=1.0-abs(2.0*n-1.0);let signal=ridge*ridge*feedback;value=signal;feedback=clamp(signal*2.0,0.0,1.0);}
        else if kind==11u {value=abs(2.0*n-1.0);}
        else if kind==12u {value=n*feedback;feedback=clamp(feedback*n*2.0,0.0,1.0);}
        let weight=amplitude*min(1.0,complexity-index);weighted+=weight*value;total+=weight;peak=max(peak,weight*value);
        depth=clamp(depth*sub_scale,1e-10,1e10);amplitude*=influence;
    }
    return select(weighted/max(total,1e-6),peak,kind==7u);
}
// Pitting is a separate, bounded sparse cell process, not thresholded fBm.
// One candidate per jittered cell, independent per-pit center/radius/angle.
// Keep the same seed under density/size edits and the exact white background.
// Slots 40..47 are authored manifest slots 32..39, moved by the exact-stock
// host before writing its longstanding 32..39 layer-space geometry packet.
fn pit_hash(site:vec2<i32>, salt:i32,seed:u32,period:i32)->f32 {
    let c=vec3<i32>(site,salt);
    if period>0 { return periodic_hash(c,seed,period); }
    return hash(c,seed);
}
fn pitting(local:vec2<f32>,extent:vec2<f32>)->f32 {
    let density=p(40u)*0.01;
    if density<=0.0 { return 1.0; }
    let size=p(41u)*0.01;let size_var=p(42u)*0.01;
    let shape_var=p(43u)*0.01;let rough=p(44u)*0.01;
    let softness=p(45u)*0.01;let softness_var=p(46u)*0.01;let depth_var=p(47u)*0.01;
    let period=i32(p(28u));let seed=u32(p(24u));
    let offset=vec2<f32>(p(11u),p(12u));
    let scales=select(vec2<f32>(p(9u),p(10u)),vec2<f32>(p(8u)),p(7u)==1.0);
    let cell=max(vec2<f32>(1.0),scales*(2.0/3.0));
    var q=rotate(local-extent*0.5-offset,radians(p(6u)))/cell;
    if period>0 {
        let r=f32(period);q=(local-offset)/max(extent,vec2<f32>(1.0))*r;
        q=q-floor(q/r)*r;
    }
    q=clamp(q,vec2<f32>(-10000000.0),vec2<f32>(10000000.0));
    let base=vec2<i32>(floor(q));
    var evolution=p(21u)/360.0;
    if p(31u)!=0.0 { evolution+=params.time_seconds*p(31u)/360.0; }
    let cycle=select(0.0,p(23u),p(22u)==1.0);
    if cycle>0.0 { evolution-=floor(evolution/cycle)*cycle; evolution/=cycle; }
    let phase=fract(evolution)*6.28318530718;
    var height=1.0;
    // Max support .43*1.5*1.25=.80625 cell widths, so the 3x3
    // neighboring stencil is complete even for extreme authored roughness.
    for(var y=-1;y<=1;y+=1) {
        for(var x=-1;x<=1;x+=1) {
            let site=base+vec2<i32>(x,y);
            if pit_hash(site,0,seed,period)>=density { continue; }
            let center=vec2<f32>(site)+vec2<f32>(pit_hash(site,1,seed,period),pit_hash(site,2,seed,period))*0.84+vec2<f32>(0.08);
            let delta=q-center;
            let radius=clamp(size*(1.0+(pit_hash(site,3,seed,period)-0.5)*size_var),0.025,0.43);
            let aspect=1.0+0.5*shape_var*pit_hash(site,4,seed,period);
            if dot(delta,delta)>radius*radius*aspect*aspect*1.5625 {continue;}
            let direction=pit_hash(site,5,seed,period)*6.28318530718;
            let v=rotate(delta,direction)/vec2<f32>(aspect,1.0/aspect);
            var angle=0.0;if dot(v,v)>0.0 {angle=atan2(v.y,v.x);}
            // Continuous angular harmonics create chipped, non-perfect rims
            // without painting a bright ring or introducing a lattice seam.
            let a=pit_hash(site,6,seed,period)*6.28318530718;
            let b=pit_hash(site,7,seed,period)*6.28318530718;
            let c=pit_hash(site,8,seed,period)*6.28318530718;
            let rim=1.0+rough*(0.12*sin(3.0*angle+a+phase)+0.08*sin(5.0*angle+b-phase)+0.05*sin(9.0*angle+c+phase));
            let r=length(v)/(radius*rim);
            if r>=1.0 {continue;}
            let falloff=clamp(softness+(pit_hash(site,9,seed,period)-0.5)*softness_var,0.015,1.0);
            let core=depth_var*pit_hash(site,10,seed,period);
            let pit=mix(core,1.0,smoothstep(1.0-falloff,1.0,r));
            height=min(height,pit);
        }
    }
    return height;
}
// Marble is a continuous multi-octave phase field, not a remapped
// fBm preset. Warping the periodic carrier moves real vein paths; a
// second independent mineral field changes width and secondary fine veins.
fn marble(local:vec2<f32>,extent:vec2<f32>)->f32 {
    let tile=u32(p(28u));let tiled=tile>0u;let basis=u32(p(1u));
    let center=extent*0.5;let offset=vec2<f32>(p(11u),p(12u));let sub_offset=vec2<f32>(p(18u),p(19u));
    let scales=select(vec2<f32>(p(9u),p(10u)),vec2<f32>(p(8u)),p(7u)==1.0);let cell=max(vec2<f32>(1.0),scales*(2.0/3.0));
    let rotation=radians(p(6u));let sub_rotation=radians(p(17u));
    let angle=radians(p(41u));let normal=vec2<f32>(-sin(angle),cos(angle));
    let frequency=p(40u);let distortion=p(42u)*0.01;let width=p(43u)*0.01;let softness=p(44u)*0.01;let variation=p(45u)*0.01;
    let basic=rotate(local-center-offset,rotation)/cell;
    var phase=dot(basic,normal)*frequency;
    if tiled {
        // Integer phase winding along both axes and periodic lattice warp
        // ensure both sides repeat. Tile intentionally quantizes direction.
        let uv=(local-offset)/max(extent,vec2<f32>(1.0));
        var harmonic=round(normal*frequency*f32(tile));
        if all(harmonic==vec2<f32>(0.0)){harmonic=select(vec2<f32>(0.0,sign(normal.y)),vec2<f32>(sign(normal.x),0.0),abs(normal.x)>abs(normal.y));}
        phase=dot(fract(uv),harmonic);
    }
    let complexity=p(14u);let influence=p(15u)*0.01;let sub_scale=p(16u)*0.01;
    let cycle=select(0.0,p(23u),p(22u)==1.0);
    var evolution=p(21u)/360.0;if p(31u)!=0.0{evolution+=(params.time_seconds*p(31u))/360.0;}if cycle>0.0{evolution-=floor(evolution/cycle)*cycle;}
    let seed=u32(p(24u));let shift=hash(vec3<i32>(7,12,0),seed);
    var warp=0.0;var mineral=0.0;var total=0.0;var depth=1.0;var amplitude=1.0;
    for(var i=0u;i<20u&&f32(i)<complexity&&amplitude>0.0;i+=1u){
        let index=f32(i);let origin=center+offset*select(1.0,depth,p(13u)==1.0)+sub_offset*select(index,0.0,p(20u)==1.0);
        var period=0;var uv=rotate(rotate(local-origin,rotation)/cell,index*sub_rotation)/depth;
        if tiled {period=i32(clamp(round(f32(tile)/depth),1.0,4096.0));uv=(local-offset-sub_offset*index)/max(extent,vec2<f32>(1.0))*f32(period);}
        let weight=amplitude*min(1.0,complexity-index);let z=index*7.31;
        let a=clamp(family_sample(uv,evolution,cycle,z,seed+i,basis,period),0.0,1.0)-0.5;
        let b=clamp(family_sample(uv+vec2<f32>(13.7,9.3),evolution,cycle,z+3.1,(seed+i)^170u,basis,period),0.0,1.0)-0.5;
        warp+=weight*a;mineral+=weight*b;total+=weight;depth=clamp(depth*sub_scale,1e-10,1e10);amplitude*=influence;
    }
    warp/=max(total,1e-6);mineral/=max(total,1e-6);
    phase+=shift+warp*distortion*3.5;
    let distance=abs(fract(phase+0.5)-0.5)*2.0;
    let span=clamp(width*(1.0+2.2*mineral*variation),0.005,0.9);
    let transition=max(0.001,span*softness);
    let principal=smoothstep(span-transition,span,distance);
    // Irregular satellite vein fades with the independent mineral field.
    // Main dark vein remains clearly defined; white body retains subtle grain.
    let satellite_distance=abs(fract(phase+0.75+mineral*0.4)-0.5)*2.0;
    let satellite=(1.0-smoothstep(span*0.08,span*0.35,satellite_distance))*smoothstep(-0.16,0.15,mineral)*variation*0.36;
    let body=clamp(1.0-variation*(0.12-mineral*0.18),0.0,1.0);
    return clamp(principal*body*(1.0-satellite),0.0,1.0);
}

// Finite, sparsely distributed scratches are genuine grooves, not an
// elongated noise remap. Hash the periodic site identity separately from
// its unwrapped spatial position so a groove crossing a tile edge continues
// naturally across the opposite edge. Each site carries fixed independent
// length, width and direction, including when density is edited.
fn scratch_hash(site:vec2<i32>,salt:i32,seed:u32,period:vec2<i32>)->f32 {
    var cell=site;
    if period.x>0 {cell=((site%period)+period)%period;}
    return hash(vec3<i32>(cell,salt),seed);
}
fn scratches(local:vec2<f32>,extent:vec2<f32>)->f32 {
    let density=p(40u)*0.01;
    let depth=p(49u)*0.01;
    if density<=0.0||depth<=0.0{return 1.0;}
    let length_mean=p(41u)*0.005;
    let length_random=p(42u)*0.01;
    let width_mean=p(43u)*0.005;
    let width_random=p(44u)*0.01;
    let direction=radians(p(45u)+p(6u));
    let scatter=radians(p(46u));
    let curvature=p(47u)*0.01;
    let irregularity=p(48u)*0.01;
    let softness=p(50u)*0.01;
    let tile=i32(p(28u));
    let seed=u32(p(24u));
    let offset=vec2<f32>(p(11u),p(12u));
    let scales=select(vec2<f32>(p(9u),p(10u)),vec2<f32>(p(8u)),p(7u)==1.0);
    var cell=max(vec2<f32>(1.0),scales*(2.0/3.0));
    var period=vec2<i32>(0);
    var q=(local-extent*0.5-offset)/cell;
    if tile>0 {
        // Define the repeat cell count on the shorter image side, and keep
        // lattice cells approximately square on non-square facade textures.
        let ratio=max(extent,vec2<f32>(1.0))/max(1.0,min(extent.x,extent.y));
        period=vec2<i32>(clamp(round(ratio*f32(tile)),vec2<f32>(1.0),vec2<f32>(4096.0)));
        let repeat=vec2<f32>(period);
        cell=max(extent,vec2<f32>(1.0))/repeat;
        q=fract((local-offset)/max(extent,vec2<f32>(1.0)))*repeat;
    }
    q=clamp(q,vec2<f32>(-10000000.0),vec2<f32>(10000000.0));
    let base=vec2<i32>(floor(q));
    // A groove's half-length is <= .70 cell, curvature <= .12 and edge
    // width <= .12. Including jitter [0.10,0.90] and anti-alias support,
    // the fixed 5x5 stencil covers even the extreme authored values.
    // Most sites reject on density or conservative radial bounding first.
    let aa=min(0.25,0.5/min(cell.x,cell.y));
    var height=1.0;
    for(var y=-2;y<=2;y+=1){
        for(var x=-2;x<=2;x+=1){
            let site=base+vec2<i32>(x,y);
            if scratch_hash(site,0,seed,period)>=density{continue;}
            let center=vec2<f32>(site)+vec2<f32>(0.1)+0.8*vec2<f32>(scratch_hash(site,1,seed,period),scratch_hash(site,2,seed,period));
            let delta=q-center;
            if dot(delta,delta)>1.44{continue;}
            let half_len=clamp(length_mean*(1.0+length_random*(2.0*scratch_hash(site,3,seed,period)-1.0)),0.025,0.70);
            let half_width=clamp(width_mean*(1.0+width_random*(2.0*scratch_hash(site,4,seed,period)-1.0)),0.0005,0.10);
            let angle=direction+scatter*(2.0*scratch_hash(site,5,seed,period)-1.0);
            let v=rotate(delta,angle);
            let t=v.x/half_len;
            if abs(t)>1.0+aa/max(half_len,0.025){continue;}
            let u=clamp(t,-1.0,1.0);
            let bend=0.12*curvature*(2.0*scratch_hash(site,6,seed,period)-1.0)*(u*u-0.5);
            let phase=scratch_hash(site,7,seed,period)*6.28318530718;
            let ragged=0.035*irregularity*sin(u*9.42477796077+phase);
            let width=half_width*(1.0+0.30*irregularity*sin(u*12.56637061436-phase));
            let dist=abs(v.y-bend-ragged);
            let soft=max(aa,width*max(0.015,softness));
            let edge=1.0-smoothstep(max(0.0,width-soft),width+aa,dist);
            // Analytic subpixel attenuation avoids turning a nearly
            // invisible hairline into an opaque one-pixel dark band.
            let coverage=min(1.0,width/max(aa,0.00001));
            let end=1.0-smoothstep(max(0.0,1.0-max(0.13,aa/half_len)),1.0+aa/half_len,abs(t));
            height=min(height,1.0-depth*edge*coverage*end);
        }
    }
    return clamp(height,0.0,1.0);
}

fn fractal(local:vec2<f32>,extent:vec2<f32>)->f32 {
    if p(0u)==13.0 {return pitting(local,extent);}
    if p(0u)==14.0 {return marble(local,extent);}
    if p(0u)==15.0 {return scratches(local,extent);}
    if p(0u)<9.0&&p(28u)==0.0{return fractal_legacy(local,extent);}
    return fractal_family(local,extent);
}

fn tone(gray: f32) -> f32 {
    let value = (gray - 0.5) * p(3u) * 0.01 + 0.5 + p(4u) * 0.01;
    var mapped = value;
    switch u32(p(5u)) {
        case 0u: { mapped = clamp(value, 0.0, 1.0); }
        case 1u: { mapped = clamp(0.5 + 0.5 * tanh(2.0 * (value - 0.5)) / tanh(1.0), 0.0, 1.0); }
        case 2u: { mapped = 1.0 - abs(2.0 * fract(value * 0.5) - 1.0); }
        default: {}
    }
    mapped = select(mapped, 1.0 - mapped, p(2u) == 1.0);
    if p(29u)!=0.0||p(30u)!=1.0{mapped=mix(p(29u),p(30u),clamp(mapped,0.0,1.0));}
    return mapped;
}

fn blend(base: vec3<f32>, gray: f32, mode: u32) -> vec3<f32> {
    let value = vec3<f32>(gray);
    switch mode {
        case 2u: { return base + value; }
        case 3u: { return base * value; }
        case 4u: { return 1.0 - (1.0 - base) * (1.0 - value); }
        case 5u: { return select(2.0 * base * value, 1.0 - 2.0 * (1.0 - base) * (1.0 - value), base > vec3<f32>(0.5)); }
        case 6u: { return abs(base - value); }
        default: { return value; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height {
        return;
    }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let mode = u32(p(26u));
    if input.a <= 0.0 || (mode != 0u && p(25u) == 0.0) || p(27u) == 100.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let column_x = vec2<f32>(p(32u), p(33u));
    let column_y = vec2<f32>(p(34u), p(35u));
    let local = mat2x2<f32>(column_x, column_y) * vec2<f32>(gid.xy)
        + vec2<f32>(p(36u), p(37u)) + vec2<f32>(0.5);
    let gray = tone(fractal(local, vec2<f32>(p(38u), p(39u))));
    let opacity = p(25u) * 0.01;
    let original = p(27u) * 0.01;
    let applied = blend(input.rgb / input.a, gray, mode) * input.a;
    var result = mix(input, vec4<f32>(applied, input.a), opacity * (1.0 - original));
    if mode == 0u {
        result = mix(vec4<f32>(applied, input.a) * opacity, input, original);
    }
    if params.hdr == 0u {
        result = vec4<f32>(clamp(result.rgb, vec3<f32>(0.0), vec3<f32>(result.a)), result.a);
    }
    textureStore(destination, pixel, result);
}
