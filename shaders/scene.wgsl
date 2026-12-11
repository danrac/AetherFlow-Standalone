fn blocked(point:vec3<f32>, direction:vec3<f32>, limit:f32,bias:f32,tolerance:f32)->bool {
    let opaque_count=data[7]&65535u;
    for(var i=0u;i<opaque_count;i+=1u) {
        let base=data[6]+i*12u;
        let origin=vector(base,0u).xyz;
        let e1=vector(base,1u).xyz-origin;let e2=vector(base,2u).xyz-origin;
        if tolerance>0.0 && abs(dot(point-origin,unit(cross(e1,e2))))<bias {continue;}
        let h=cross(direction,e2);let det=dot(e1,h);
        if abs(det)<1e-9 {continue;}
        let delta=point-origin;let u=dot(delta,h)/det;
        if u < -tolerance || u > 1.0+tolerance {continue;}
        let q=cross(delta,e1);let v=dot(direction,q)/det;
        if v < -tolerance || u+v > 1.0+tolerance {continue;}
        let t=dot(e2,q)/det;
        if t>bias && t<limit-bias {return true;}
    }
    return false;
}
fn transparent_transport(point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->vec3<f32> {
    let opaque_count=data[7]&65535u;
    let transparent_count=(data[7]>>16u)&8191u;
    let start=data[6]+opaque_count*12u;
    var result=vec3<f32>(1.0);
    for(var i=0u;i<transparent_count;i+=1u) {
        let base=start+i*16u;
        let origin=vector(base,0u).xyz;
        let e1=vector(base,1u).xyz-origin;let e2=vector(base,2u).xyz-origin;
        if tolerance>0.0 && abs(dot(point-origin,unit(cross(e1,e2))))<bias {continue;}
        let h=cross(direction,e2);let det=dot(e1,h);
        if abs(det)<1e-9 {continue;}
        let delta=point-origin;let u=dot(delta,h)/det;
        if u < -tolerance || u > 1.0+tolerance {continue;}
        let q=cross(delta,e1);let v=dot(direction,q)/det;
        if v < -tolerance || u+v > 1.0+tolerance {continue;}
        let t=dot(e2,q)/det;
        if t>bias && t<limit-bias {
            let payload=vector(base,3u);
            result*=payload.x*payload.yzw;
        }
    }
    return result;
}
fn background_start()->u32 {
    let opaque_count=data[7]&65535u;
    let transparent_count=(data[7]>>16u)&8191u;
    return data[6]+opaque_count*12u+transparent_count*16u;
}
fn background_pixel(x:u32,y:u32)->vec4<f32> {
    if (data[7]&0x80000000u)!=0u {
        return textureLoad(gpu_background,vec2<i32>(i32(x),i32(y)),0);
    }
    return vector(background_start()+(y*data[0]+x)*4u,0u);
}
fn background_refraction(pixel:vec2<f32>,normal:vec3<f32>,ior:f32)->vec4<f32> {
    let edge=min(sqrt(normal.x*normal.x+normal.y*normal.y),1.0);
    let clamped_ior=clamp(ior,1.0,3.0);
    let eta=clamp((clamped_ior-1.0)/clamped_ior,0.0,0.6666667);
    let distance=12.0*eta*edge;
    let max_pixel=vec2<f32>(f32(data[0]-1u),f32(data[1]-1u));
    let position=clamp(pixel+normal.xy*distance,vec2<f32>(0.0),max_pixel);
    let low=vec2<u32>(u32(floor(position.x)),u32(floor(position.y)));
    let high=vec2<u32>(min(low.x+1u,data[0]-1u),min(low.y+1u,data[1]-1u));
    let fraction=fract(position);
    let top=background_pixel(low.x,low.y)*(1.0-fraction.x)+background_pixel(high.x,low.y)*fraction.x;
    let bottom=background_pixel(low.x,high.y)*(1.0-fraction.x)+background_pixel(high.x,high.y)*fraction.x;
    return top*(1.0-fraction.y)+bottom*fraction.y;
}
fn shadow_transport(input_point:vec3<f32>,light:vec4<f32>,settings:vec4<f32>)->vec3<f32> {
    if settings.y<=0.0 {return vec3<f32>(1.0);}
    var point=input_point; if settings.w>0.0 {point=round(point*64.0)/64.0;}
    var delta=light.xyz;if light.w>0.0 {delta-=point;}
    let dir=unit(delta);var axis=vec3<f32>(1.0,0.0,0.0);if abs(dir.y)<0.9 {axis=vec3<f32>(0.0,1.0,0.0);}
    let u=unit(cross(dir,axis));let v=cross(dir,u);
    var count=1u;if settings.w>0.0 {count=u32(settings.y);}
    let radius=settings.w;
    let disc=array<vec2<f32>,16>(vec2<f32>(1.0,0.0),vec2<f32>(-0.7373688817024231,0.6754903197288513),vec2<f32>(0.08742572367191315,-0.9961710572242737),vec2<f32>(0.6084388494491577,0.7936007380485535),vec2<f32>(-0.9847134947776794,-0.1741819530725479),vec2<f32>(0.843755304813385,-0.536728024482727),vec2<f32>(-0.2596043050289154,0.9657150506973267),vec2<f32>(-0.4609070122241974,-0.8874484300613403),vec2<f32>(0.9393212795257568,0.3430386185646057),vec2<f32>(-0.9243455529212952,0.3815564215183258),vec2<f32>(0.4238460063934326,-0.9057343006134033),vec2<f32>(0.29928386211395264,0.9541641473770142),vec2<f32>(-0.8652111887931824,-0.5014075636863708),vec2<f32>(0.9766757488250732,-0.21471942961215973),vec2<f32>(-0.5751294493675232,0.818062424659729),vec2<f32>(-0.12851068377494812,-0.9917080998420715));
    var visible=vec3<f32>(0.0);
    for(var i=0u;i<count;i++) {
        var r=0.0;if count>1u {r=sqrt((f32(i)+0.5)/f32(count))*radius;}
        let cs=disc[i].x;let sn=disc[i].y;
        var ray=dir;if light.w>0.0 {ray=delta;}
        ray+=r*(u*cs+v*sn);if settings.w>0.0 {ray=round(ray*4096.0)/4096.0;}var limit=1e12;if light.w>0.0 {limit=length(ray);}
        if !blocked(point,unit(ray),limit,settings.z,select(0.0,0.00001,settings.w>0.0)){
            visible+=transparent_transport(point,unit(ray),limit,settings.z,select(0.0,0.00001,settings.w>0.0));
        }
    }return visible/f32(count);
}
// Tile-binned triangles. CPU supplies world/camera geometry; GPU owns coverage,
// reciprocal depth, perspective interpolation and per-pixel conventional lighting.
@group(0) @binding(0) var<storage, read> data: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var gpu_background: texture_2d<f32>;
fn vector(base: u32, index: u32) -> vec4<f32> {
    let at = base + index * 4u;
    return vec4<f32>(bitcast<f32>(data[at]),bitcast<f32>(data[at+1u]),bitcast<f32>(data[at+2u]),bitcast<f32>(data[at+3u]));
}
fn addressed(i: i32, size: i32, mode: f32) -> u32 {
    if mode<1.5 {return u32(clamp(i,0,size-1));}
    var period=size;if mode>2.5 {period=size*2;}
    let p=((i%period)+period)%period;
    if mode>2.5 && p>=size {return u32(period-1-p);}return u32(p);
}
fn texel(info: vec4<f32>, pos: vec2<i32>) -> vec4<f32> {
    let x=addressed(pos.x,i32(info.y),info.w);let y=addressed(pos.y,i32(info.z),info.w);
    return vector(data[5],u32(info.x)+y*u32(info.y)+x);
}
fn sample_level(info: vec4<f32>, coords: vec2<f32>, mapping: vec4<f32>) -> vec4<f32> {
    var uv=coords*mapping.xy+mapping.zw;
    if info.w<1.5 {uv=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0));} else {
        var period=1.0;if info.w>2.5 {period=2.0;}
        uv=uv-floor(uv/period)*period;
    }
    let xy=vec2<f32>(uv.x,1.0-uv.y)*info.yz-vec2<f32>(0.5);
    let lo=vec2<i32>(floor(xy));let hi=lo+vec2<i32>(1);let f=fract(xy);
    let p=texel(info,lo)*(1.0-f.x)*(1.0-f.y)+texel(info,vec2<i32>(hi.x,lo.y))*f.x*(1.0-f.y)+texel(info,vec2<i32>(lo.x,hi.y))*(1.0-f.x)*f.y+texel(info,hi)*f.x*f.y;
    return p;
}
fn level_info(info:vec4<f32>, level:u32) -> vec4<f32> {
    var result=info;
    for(var i=0u;i<level;i++){result=vec4<f32>(result.x+result.y*result.z,max(floor(result.yz*0.5),vec2<f32>(1.0)),result.w);}
    return result;
}
fn sample_image(info:vec4<f32>, uv:vec2<f32>, mapping:vec4<f32>, lod:f32) -> vec4<f32> {
    let low=u32(floor(lod));let high=u32(ceil(lod));
    let p=mix(sample_level(level_info(info,low),uv,mapping),sample_level(level_info(info,high),uv,mapping),fract(lod));
    if p.a>1e-8 {return vec4<f32>(p.rgb/p.a,p.a);}return vec4<f32>(0.0);
}
// Longitude wraps independently of latitude; no alpha unpremultiplication.
fn environment_level(uv:vec2<f32>,level:u32)->vec3<f32> {
    var w=256u;var h=128u;var offset=0u;
    for(var i=0u;i<level;i++){offset+=w*h;w=max(w/2u,1u);h=max(h/2u,1u);}
    let xy=uv*vec2<f32>(f32(w),f32(h))-vec2<f32>(0.5);let lo=vec2<i32>(floor(xy));let f=fract(xy);
    var rgb=vec3<f32>(0.0);
    for(var y=0i;y<2i;y++){for(var x=0i;x<2i;x++){
        let ix=addressed(lo.x+x,i32(w),2.0);let iy=addressed(lo.y+y,i32(h),1.0);
        let weight=select(1.0-f.x,f.x,x==1)*select(1.0-f.y,f.y,y==1);
        rgb+=vector(data[5],offset+iy*w+ix).rgb*weight;
    }}return rgb;
}
fn environment_reflection(n:vec3<f32>,v:vec3<f32>,roughness:f32,yaw:f32)->vec3<f32> {
    let r=2.0*dot(n,v)*n-v;let s=sin(yaw);let c=cos(yaw);
    let x=r.x*c-r.z*s;let z=r.z*c+r.x*s;
    let uv=vec2<f32>(atan2(x,z)/6.28318530718+0.5,acos(clamp(-r.y,-1.0,1.0))/3.14159265359);
    let lod=clamp(roughness,0.0,1.0)*8.0;
    return mix(environment_level(uv,u32(floor(lod))),environment_level(uv,u32(ceil(lod))),fract(lod));
}
fn fresnel(color:vec3<f32>,metal:f32,ior:f32,cosine:f32)->vec3<f32> {
    let ratio=(ior-1.0)/(ior+1.0);let f0=mix(vec3<f32>(ratio*ratio),color,metal);
    return f0+(vec3<f32>(1.0)-f0)*pow(1.0-clamp(cosine,0.0,1.0),5.0);
}
fn brdf(color:vec3<f32>,n:vec3<f32>,v:vec3<f32>,l:vec3<f32>,roughness:f32,metal:f32,ior:f32)->vec3<f32> {
    let nv=max(dot(n,v),0.0);let nl=max(dot(n,l),0.0);if nv<=0.0 || nl<=0.0 {return vec3<f32>(0.0);}
    let h=unit(v+l);let nh=max(dot(n,h),0.0);let vh=max(dot(v,h),0.0);
    let r=max(roughness,0.08);let a2=r*r*r*r;let den=nh*nh*(a2-1.0)+1.0;
    let d=a2/(3.14159265359*den*den);
    let gv=2.0*nv/(nv+sqrt(a2+(1.0-a2)*nv*nv));let gl=2.0*nl/(nl+sqrt(a2+(1.0-a2)*nl*nl));
    let spec=d*gv*gl/max(4.0*nv*nl,1e-12);let f=fresnel(color,metal,ior,vh);
    return ((vec3<f32>(1.0)-f)*(1.0-metal)*color/3.14159265359+f*spec)*nl;
}
fn edge(a: vec2<f32>, b: vec2<f32>, p: vec2<f32>) -> f32 {
    return (b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
}
fn unit(v: vec3<f32>) -> vec3<f32> { return v / max(length(v), 1e-12); }
fn world_vertex(base: u32, index: u32) -> vec3<f32> {
    var point = vector(base, 3u + index).xyz;
    let settings = vector(base, 68u);
    if vector(base,71u).x<=0.5 && settings.w > 0.5 {
        let height = sample_level(vector(base, 58u), vector(base, 15u + index).xy, vector(base, 19u)).a;
        point.z += (height - 0.5) * settings.z;
    }
    return point;
}
fn screen_vertex(base: u32, index: u32, point: vec3<f32>) -> vec3<f32> {
    let settings = vector(base, 68u);
    if vector(base,71u).x>0.5 || settings.w <= 0.5 { return vector(base, index).xyz; }
    let dimensions = vector(base, 67u);
    let delta = point - vector(base, 7u).xyz;
    let camera = vec3<f32>(
        dot(vector(base, 64u).xyz, delta),
        dot(vector(base, 65u).xyz, delta),
        dot(vector(base, 66u).xyz, delta));
    let reciprocal = 1.0 / max(dimensions.z - camera.z, 1e-6);
    let x = dimensions.x * 0.5 + camera.x * dimensions.z * reciprocal;
    let y = dimensions.y * 0.5 + camera.y * dimensions.z * reciprocal;
    return vec3<f32>((x - settings.x) * dimensions.w, (y - settings.y) * dimensions.w, reciprocal);
}
fn scene_packet_scalar(base:u32,index:u32)->f32 {
    let record=vector(base,64u+index/4u);
    return record[index%4u];
}
// Each plane is stored as (value-at-origin, dx, dy), with a high/low f32
// pair for each coefficient. Fused multiply-adds keep the local evaluation
// stable without doing per-pixel software binary64 arithmetic.
fn scene_plane_pair(base:u32,plane:u32,p:vec2<f32>)->vec2<f32> {
    let start=2u+plane*6u;
    let x=p.x-vector(base,64u).x;
    let y=p.y-vector(base,64u).y;
    let origin_hi=scene_packet_scalar(base,start);
    let origin_lo=scene_packet_scalar(base,start+1u);
    let dx_hi=scene_packet_scalar(base,start+2u);
    let dx_lo=scene_packet_scalar(base,start+3u);
    let dy_hi=scene_packet_scalar(base,start+4u);
    let dy_lo=scene_packet_scalar(base,start+5u);
    let high=fma(dy_hi,y,fma(dx_hi,x,origin_hi));
    let low=fma(dy_lo,y,fma(dx_lo,x,origin_lo));
    return vec2<f32>(high,low);
}
fn scene_plane_value(base:u32,plane:u32,p:vec2<f32>)->f32 {
    let pair=scene_plane_pair(base,plane,p);
    return pair.x+pair.y;
}
fn scene_plane_ratio(base:u32,numerator_plane:u32,p:vec2<f32>)->f32 {
    let numerator=scene_plane_pair(base,numerator_plane,p);
    let denominator=scene_plane_pair(base,0u,p);
    let quotient=numerator.x/denominator.x;
    let residual=fma(-quotient,denominator.x,numerator.x)+numerator.y-quotient*denominator.y;
    return quotient+residual/(denominator.x+denominator.y);
}
fn perspective_uv(base:u32,p:vec2<f32>,s0:vec3<f32>,s1:vec3<f32>,s2:vec3<f32>,a:f32,b:f32,c:f32,z:f32)->vec2<f32> {
    if vector(base,71u).x>0.5 {
        return vec2<f32>(scene_plane_ratio(base,1u,p),scene_plane_ratio(base,2u,p));
    }
    return (a*s0.z*vector(base,15u).xy+b*s1.z*vector(base,16u).xy+c*s2.z*vector(base,17u).xy)/z;
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= data[0] || id.y >= data[1] { return; }
    let tile = (id.y / 16u) * data[2] + id.x / 16u;
    let first = data[8u + tile*2u];
    let last = data[9u + tile*2u];
    var accumulated = vec4<f32>(0.0);
    for (var sample = 0u; sample < data[4]; sample++) {
    var offset = vec2<f32>(0.5);
    if data[4] == 4u { offset = vec2<f32>(0.25+0.5*f32(sample%2u),0.25+0.5*f32(sample/2u)); }
    if data[4] == 16u { offset=vec2<f32>(0.125+0.25*f32(sample%4u),0.125+0.25*f32(sample/4u)); }
    if data[4] == 64u { offset=vec2<f32>(0.0625+0.125*f32(sample%8u),0.0625+0.125*f32(sample/8u)); }
    let p = vec2<f32>(id.xy) + offset;
    var depth = -1.0;
    var receiver_depth = -1.0;
    var shadow_alpha = 0.0;
    var result = vec4<f32>(0.0);
    for (var index = first; index < last; index++) {
        let base = data[3] + data[index]*288u;
        let w0 = world_vertex(base, 0u);
        let w1 = world_vertex(base, 1u);
        let w2 = world_vertex(base, 2u);
        let s0 = screen_vertex(base, 0u, w0);
        let s1 = screen_vertex(base, 1u, w1);
        let s2 = screen_vertex(base, 2u, w2);
        let area = edge(s0.xy,s1.xy,s2.xy);
        if abs(area) < 1e-9 { continue; }
        let a = edge(s1.xy,s2.xy,p)/area;
        let b = edge(s2.xy,s0.xy,p)/area;
        let c = 1.0-a-b;
        if min(min(a,b),c) < -1e-7 { continue; }
        let legacy_z = a*s0.z+b*s1.z+c*s2.z;
        var z=legacy_z;
        if vector(base,71u).x>0.5 {z=scene_plane_value(base,0u,p);}
        var rgba = vector(base,12u);
        if rgba.a <= 0.0 { continue; }
        if vector(base,70u).y > 0.5 {
            if legacy_z <= receiver_depth { continue; }
            let point = (a*s0.z*w0+b*s1.z*w1+c*s2.z*w2)/z;
            var obscured = 0.0;
            for(var light_index=0u;light_index<u32(vector(base,23u).x);light_index+=1u) {
                let slot=24u+light_index*3u;
                if vector(base,slot+1u).w<=0.0 { continue; }
                let visibility=shadow_transport(point,vector(base,slot),vector(base,slot+2u));
                obscured=max(obscured,1.0-max(visibility.r,max(visibility.g,visibility.b)));
            }
            receiver_depth=legacy_z;
            shadow_alpha=rgba.a*obscured;
            continue;
        }
        if legacy_z <= depth { continue; }
        var params = vector(base,9u);
        if params.w > 0.0 {
            let point = (a*s0.z*w0+b*s1.z*w1+c*s2.z*w2)/z;
            let view = unit(vector(base,7u).xyz-point);
            var n = unit((a*s0.z*vector(base,6u).xyz+b*s1.z*vector(base,13u).xyz+c*s2.z*vector(base,14u).xyz)/z);

            var model=vector(base,20u);
            var occlusion=1.0;
            let normal_map=vector(base,60u);
            if normal_map.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=vector(base,19u);var lod=0.0;let levels=vector(base,61u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*vector(base,15u).xy;let q1=s1.z*vector(base,16u).xy;let q2=s2.z*vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*normal_map.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*normal_map.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let value=sample_image(normal_map,uv,mapping,lod).rgb*2.0-vec3<f32>(1.0);
                let tangent=vector(base,62u).xyz-n*dot(n,vector(base,62u).xyz);
                if length(tangent)>1e-12 && length(value)>1e-12 {
                    let t=unit(tangent);let sign=select(1.0,-1.0,dot(cross(n,t),vector(base,63u).xyz)<0.0);
                    n=unit(t*value.x+cross(n,t)*sign*value.y+n*value.z);
                }
            }
            let refraction_normal=n;
            if dot(n,view) < 0.0 { n = -n; }
            let maps=vector(base,58u);
            if maps.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=vector(base,19u);var lod=0.0;let levels=vector(base,59u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*vector(base,15u).xy;let q1=s1.z*vector(base,16u).xy;let q2=s2.z*vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*maps.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*maps.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let value=sample_image(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;
            }
            let light = vector(base,10u);
            var direction = vector(base,11u);direction.w*=occlusion;
            let l = unit(direction.xyz);
            let diffuse = max(dot(n,l),0.0);
            let half_vector = unit(view+l);
            let roughness = max(params.x,0.04);
            let exponent = 2.0/(roughness*roughness)-2.0;
            var spec = 0.0;
            if diffuse > 0.0 {
                // Explicit exponent-zero case avoids device-dependent pow(0,0).
                var power = 1.0;
                if exponent > 0.0 { power = pow(max(dot(n,half_vector),0.0),exponent); }
                spec = params.y * power;
            }
            var color = vector(base,8u).xyz;
            let texture=vector(base,18u);
            if texture.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=vector(base,19u);
                var lod=0.0;let levels=vector(base,20u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*vector(base,15u).xy;let q1=s1.z*vector(base,16u).xy;let q2=s2.z*vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*texture.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*texture.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let sample=sample_image(texture,uv,mapping,lod);color*=sample.rgb;rgba.a*=sample.a;
            }
            var rgb = color*(direction.w+params.z)+light.xyz*light.w*(color*diffuse+vec3<f32>(spec));
            if model.y>0.0 {let f=fresnel(color,model.z,model.w,abs(dot(n,view)));rgb=color*params.z+(vec3<f32>(1.0)-f)*(1.0-model.z)*color*direction.w+light.xyz*light.w*brdf(color,n,view,l,params.x,model.z,model.w);}
            let fill=vector(base,21u);
            if fill.w>0.0 {
                let fill_direction=unit(vector(base,22u).xyz);
                let fill_diffuse=max(dot(n,fill_direction),0.0);
                var fill_spec=0.0;
                if fill_diffuse>0.0 {
                    var power=1.0;
                    if exponent>0.0 {power=pow(max(dot(n,unit(view+fill_direction)),0.0),exponent);}
                    fill_spec=params.y*power;
                }
                if model.y>0.0 {rgb+=fill.xyz*fill.w*brdf(color,n,view,fill_direction,params.x,model.z,model.w);}else{rgb+=fill.xyz*fill.w*(color*fill_diffuse+vec3<f32>(fill_spec));}
            }
            for(var index=0u;index<u32(vector(base,23u).x);index+=1u) {
                let v=vector(base,24u+index*3u);let radiance=vector(base,25u+index*3u);let settings=vector(base,26u+index*3u);
                var delta=v.xyz;var limit=1e12;var attenuation=1.0;
                if v.w>0.0 {delta-=point;limit=length(delta);attenuation=settings.x*settings.x/max(dot(delta,delta),settings.x*settings.x*0.0001);}
                let direction=unit(delta);let diffuse=max(dot(n,direction),0.0);
                if diffuse<=0.0 {continue;}
                let transport=shadow_transport(point,v,settings);
                if max(transport.x,max(transport.y,transport.z))<=0.0 {continue;}
                var power=1.0;if exponent>0.0 {power=pow(max(dot(n,unit(view+direction)),0.0),exponent);}
                var response=color*diffuse+vec3<f32>(params.y*power);if model.y>0.0 {response=brdf(color,n,view,direction,params.x,model.z,model.w);}
                rgb+=radiance.xyz*radiance.w*attenuation*transport*response;
            }
            let harmonics=array<f32,9>(0.2820947918,0.4886025119*n.y,0.4886025119*n.z,0.4886025119*n.x,1.0925484306*n.x*n.y,1.0925484306*n.y*n.z,0.3153915653*(3.0*n.z*n.z-1.0),1.0925484306*n.x*n.z,0.5462742153*(n.x*n.x-n.y*n.y));
            var irradiance=vec3<f32>(0.0);for(var i=0u;i<9u;i+=1u) {irradiance+=vector(base,48u+i).xyz*harmonics[i];}
            let f=fresnel(color,model.z,model.w,abs(dot(n,view)));
            if model.y>0.0 {rgb+=(vec3<f32>(1.0)-f)*(1.0-model.z)*color*max(irradiance,vec3<f32>(0.0))*occlusion;}else{rgb+=color*max(irradiance,vec3<f32>(0.0))*occlusion;}
            let env=vector(base,57u);
            if env.x>0.0 {let reflection=environment_reflection(n,view,params.x,env.y);if model.y>0.0 {rgb+=f*reflection;}else{rgb+=params.y*reflection;}}
            // Screen refraction is a feature-gated sample of the resident
            // composited background entering this 3D group. Legacy documents
            // keep their established environment-only transmission response.
            let transmission=clamp(vector(base,69u).w,0.0,1.0);
            if transmission>0.0 {
                var transmitted=max(irradiance,vec3<f32>(0.0))*color*occlusion;
                if env.x>0.0 { transmitted+=environment_reflection(n,view,params.x,env.y)*0.25; }
                var has_screen=false;
                if (data[7]&0x40000000u)!=0u {
                    let sampled_background=background_refraction(p,refraction_normal,model.w);
                    if sampled_background.a>1e-6 {
                        transmitted=sampled_background.rgb/sampled_background.a;
                        has_screen=true;
                    }
                }
                let has_environment=env.x>0.0 || length(irradiance)>1e-6;
                let weight=select(0.0,transmission,has_screen || has_environment);
                rgb=mix(rgb,transmitted,weight);
            }
            rgba = vec4<f32>(rgb*rgba.a,rgba.a);

        }
        if vector(base,70u).x > 0.5 {
            let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
            let texture=vector(base,18u);
            let sample=sample_image(texture,uv,vector(base,19u),0.0);
            rgba=vec4<f32>(rgba.rgb*sample.rgb*sample.a,rgba.a*sample.a);
        }
        if rgba.a<=0.0 {continue;}
        depth = legacy_z;
        result = rgba;
    }
    if receiver_depth > depth && shadow_alpha > 0.0 {
        result = result*(1.0-shadow_alpha)+vec4<f32>(0.0,0.0,0.0,shadow_alpha);
    }
    accumulated += result / f32(data[4]);
    }
    output[id.y*data[0]+id.x] = accumulated;
}
