fn triangle_points_block(origin:vec3<f32>,corner1:vec3<f32>,corner2:vec3<f32>,point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->bool {
    let e1 = corner1 - origin;
    let e2 = corner2 - origin;
    if tolerance > 0.0 && abs(dot(point-origin, unit(cross(e1,e2)))) < bias { return false; }
    let h = cross(direction, e2);
    let det = dot(e1, h);
    if abs(det) < 1e-9 { return false; }
    let delta = point - origin;
    let u = dot(delta, h) / det;
    if u < -tolerance || u > 1.0+tolerance { return false; }
    let q = cross(delta, e1);
    let v = dot(direction, q) / det;
    if v < -tolerance || u+v > 1.0+tolerance { return false; }
    let t = dot(e2, q) / det;
    return t > bias && t < limit-bias;
}

fn triangle_blocks(index:u32,point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->bool {
    let base=data[6]+index*12u;
    return triangle_points_block(vector(base,0u).xyz,vector(base,1u).xyz,vector(base,2u).xyz,point,direction,limit,bias,tolerance);
}

// Header word4 high bits are zero for every legacy scene packet.
fn opaque_shadow_count()->u32{
    return (data[4]&0xffff0000u)|(data[7]&65535u);
}
fn shadow_records_end() -> u32 {
    let opaque_count=opaque_shadow_count();
    let transparent_count=(data[7]>>16u)&8191u;
    return data[6]+opaque_count*12u+transparent_count*16u;
}

fn shadow_bounds_hit(base: u32, point: vec3<f32>, direction: vec3<f32>, limit: f32) -> bool {
    let lo = vector(base, 0u).xyz;
    let hi = vector(base, 1u).xyz;
    var near = 0.0;
    var far = limit;
    for (var axis = 0u; axis < 3u; axis += 1u) {
        let d = direction[axis];
        let p = point[axis];
        if d == 0.0 {
            if p < lo[axis] || p > hi[axis] { return false; }
        } else {
            let a = (lo[axis] - p) / d;
            let b = (hi[axis] - p) / d;
            near = max(near, min(a,b));
            far = min(far, max(a,b));
            if near > far { return false; }
        }
    }
    return true;
}

fn legacy_blocked(point:vec3<f32>, direction:vec3<f32>, limit:f32,bias:f32,tolerance:f32)->bool {
    let opaque_count=opaque_shadow_count();
    if (data[7] & 0x20000000u) == 0u {
        for (var i = 0u; i < opaque_count; i += 1u) {
            if triangle_blocks(i, point, direction, limit, bias, tolerance) { return true; }
        }
        return false;
    }
    let tree = shadow_records_end();
    let nodes = data[tree+3u];
    var node = 0u;
    while node < nodes {
        let base = tree + node * 12u;
        if !shadow_bounds_hit(base, point, direction, limit) {
            node = data[base+3u];
            continue;
        }
        let first = data[base+7u];
        let count = data[base+8u];
        for (var i = 0u; i < count; i += 1u) {
            if triangle_blocks(first+i, point, direction, limit, bias, tolerance) { return true; }
        }
        node += 1u;
    }
    return false;
}
// Local extension follows the original opaque/transparent/tree suffix.
// It never changes AO's nearest predicate or secondary ray packets.
fn legacy_shadow_end()->u32{
    let end=shadow_records_end();
    if (data[7]&0x20000000u)!=0u{return end+data[end+3u]*12u;}
    return end;
}
fn local_shadow_bounds_hit(base:u32,translation:vec3<f32>,point:vec3<f32>,direction:vec3<f32>,limit:f32)->bool{
    // Bounds and final vertices use the same exact f32 addition. Enlarge
    // the legacy world-space barycentric/rounding envelope, never compare
    // an imprecisely inverse-transformed ray against local geometry.
    let rawlo=vector(base,0u).xyz+translation;
    let rawhi=vector(base,1u).xyz+translation;
    let pad=(rawhi-rawlo)*0.00008+max(max(abs(rawlo),abs(rawhi)),vec3<f32>(1.0))*0.0000019073486328125;
    let lo=rawlo-pad;let hi=rawhi+pad;
    var near=0.0;var far=limit;
    for(var axis=0u;axis<3u;axis+=1u){
        let d=direction[axis];let p=point[axis];
        if d==0.0{if p<lo[axis]||p>hi[axis]{return false;}}
        else{let a=(lo[axis]-p)/d;let b=(hi[axis]-p)/d;near=max(near,min(a,b));far=min(far,max(a,b));if near>far{return false;}}
    }
    return true;
}
fn local_shadow_instance(extension:u32,descriptor:u32,point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->bool{
    let source_base=extension+data[extension+3u]+data[descriptor]*4u;
    let vertices=extension+data[source_base];let faces=extension+data[source_base+1u];
    let nodes=extension+data[source_base+2u];let count=data[source_base+3u];
    let translation=vector(descriptor,1u).xyz;
    var n=0u;
    while n<count{
        let base=nodes+n*12u;
        if !local_shadow_bounds_hit(base,translation,point,direction,limit){n=data[base+3u];continue;}
        let first=data[base+7u];let len=data[base+8u];
        for(var i=0u;i<len;i+=1u){
            let f=faces+(first+i)*4u;
            let a=vector(vertices+data[f]*4u,0u).xyz+translation;
            let b=vector(vertices+data[f+1u]*4u,0u).xyz+translation;
            let c=vector(vertices+data[f+2u]*4u,0u).xyz+translation;
            // Exact native world predicate. Admission checked this vertex
            // replay bitwise; no determinant or t rescaling in local space.
            if triangle_points_block(a,b,c,point,direction,limit,bias,tolerance){return true;}
        }
        n+=1u;
    }
    return false;
}
fn local_shadow_blocked(point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->bool{
    let extension=legacy_shadow_end();let count=data[extension+1u];
    let instances=extension+data[extension+2u];var n=0u;
    while n<count{
        let base=extension+4u+n*12u;
        if !local_shadow_bounds_hit(base,vec3<f32>(0.0),point,direction,limit){n=data[base+3u];continue;}
        let first=data[base+7u];let len=data[base+8u];
        for(var i=0u;i<len;i+=1u){
            if local_shadow_instance(extension,instances+(first+i)*8u,point,direction,limit,bias,tolerance){return true;}
        }
        n+=1u;
    }
    return false;
}
fn blocked(point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->bool{
    if legacy_blocked(point,direction,limit,bias,tolerance){return true;}
    if (data[4]&16384u)!=0u{return local_shadow_blocked(point,direction,limit,bias,tolerance);}
    return false;
}
fn transparent_transport(point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32,tolerance:f32)->vec3<f32> {
    let opaque_count=opaque_shadow_count();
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
        let width=vector(base,1u).w;
        // The second half excludes the shared diagonal, so fractional
        // coverage is never applied twice on that edge.
        if width<0.0 && v<=tolerance {continue;}
        if v < -tolerance || u+v > 1.0+tolerance {continue;}
        let t=dot(e2,q)/det;
        if t>bias && t<limit-bias {
            let payload=vector(base,3u);
            if width!=0.0 {
                let info=vec4<f32>(vector(base,0u).w,abs(width),vector(base,2u).w,1.0);
                let uv=select(vec2<f32>(u+v,1.0-v),vec2<f32>(u,1.0-u-v),width<0.0);
                let alpha=sample_level(info,uv,vec4<f32>(1.0,1.0,0.0,0.0)).a;
                result*=1.0-clamp(alpha*payload.x,0.0,1.0);
            } else {
                result*=payload.x*payload.yzw;
            }
        }
    }
    return result;
}
fn background_start()->u32 {
    let end=legacy_shadow_end();
    if (data[4]&16384u)!=0u{return end+data[end];}
    return end;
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
// Optional eight-slot table immediately before the triangle header.
// delta points toward the light, emission points away from it.
fn spot_beam(index:u32, delta:vec3<f32>)->f32 {
    let start=data[3]-64u+index*8u;
    let cone=vector(start,0u);
    let inner=bitcast<f32>(data[start+4u]);
    let direction=-unit(delta);
    let c=dot(cone.xyz,direction);
    if c<cone.w {return 0.0;}
    // Unchanged legacy branch when shutters are absent/open/disabled.
    let enabled=(data[4]&4096u)!=0u && bitcast<f32>(data[start+5u])>0.0;
    if !enabled {
        if c>=inner {return 1.0;}
        return smoothstep(cone.w,inner,c);
    }
    var circular=1.0;
    if c<inner {circular=smoothstep(cone.w,inner,c);}
    // Four light-local angular half planes. No per-pixel trigonometry.
    let dstart=data[3]-192u+index*16u;
    let u=vector(dstart,0u);
    let v=vector(dstart,1u);
    let outer=vector(dstart,2u);
    let inside=vector(dstart,3u);
    let x=dot(direction,u.xyz)/c;
    let y=dot(direction,v.xyz)/c;
    let coord=vec4<f32>(-x,x,-y,y);
    let mask=u32(u.w);
    var weight=1.0;
    for(var i=0u;i<4u;i+=1u){
        if (mask&(1u<<i))==0u {continue;}
        if coord[i]>outer[i] {return 0.0;}
        if coord[i]<=inside[i] || inside[i]>=outer[i] {continue;}
        weight*=smoothstep(0.0,1.0,(outer[i]-coord[i])/(outer[i]-inside[i]));
    }
    return circular*weight;
}
// Receiver eligibility, not caster visibility. All light slots remain
// global so reflection / refraction / bounce shading can use the actual hit.
fn receiver_has_light(code:u32,slot:u32)->bool {
    if code==0u {return true;}
    return ((code-1u)&(1u<<slot))!=0u;
}
fn receiver_sh0(base:u32,code:u32)->vec3<f32>{
    if code==0u || (data[4]&8192u)==0u {return triangle_vector(base,48u).xyz;}
    let doors=select(0u,128u,(data[4]&4096u)!=0u);
    let start=data[3]-64u-doors-1024u;
    return vector(start+4u*(code-1u),0u).xyz;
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
// Dummy 16-byte bindings when denoise is disabled; full-size only by request.
@group(0) @binding(4) var<storage, read_write> reflection_radiance: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> reflection_guides: array<vec4<u32>>;

fn vector(base: u32, index: u32) -> vec4<f32> {
    let at = base + index * 4u;
    return vec4<f32>(bitcast<f32>(data[at]),bitcast<f32>(data[at+1u]),bitcast<f32>(data[at+2u]),bitcast<f32>(data[at+3u]));
}
// Resident scene path stores immutable texels independently of projected
// geometry. Legacy packed fixtures continue reading the inline atlas.
@group(0) @binding(6) var<storage, read> resident_atlas: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> resident_ordered_bins: array<u32>;
fn atlas_vector(index:u32)->vec4<f32>{
    if (data[4]&512u)!=0u { return resident_atlas[index]; }
    return vector(data[5],index);
}

fn addressed(i: i32, size: i32, mode: f32) -> u32 {
    if mode<1.5 {return u32(clamp(i,0,size-1));}
    var period=size;if mode>2.5 {period=size*2;}
    let p=((i%period)+period)%period;
    if mode>2.5 && p>=size {return u32(period-1-p);}return u32(p);
}
fn axis_address(encoded:f32,axis:u32)->f32 {
    if encoded < 8.0 {return encoded;}
    let packed=u32(encoded)-8u;
    return f32(select(packed%8u,packed/8u,axis==1u));
}
fn transparent_border(code:f32)->bool {
    return axis_address(code,0u)==4.0 || axis_address(code,1u)==4.0;
}
fn covered(info:vec4<f32>,coords:vec2<f32>,mapping:vec4<f32>)->bool {
    let uv=coords*mapping.xy+mapping.zw;
    return (axis_address(info.w,0u)!=4.0 || (uv.x>=0.0 && uv.x<=1.0))
        && (axis_address(info.w,1u)!=4.0 || (uv.y>=0.0 && uv.y<=1.0));
}
fn texture_phase(value:f32,mode:f32)->f32 {
    if mode==4.0 {return value;}
    if mode<1.5 {return clamp(value,0.0,1.0);}
    let period=select(1.0,2.0,mode>2.5);
    return value-floor(value/period)*period;
}
fn texel(info: vec4<f32>, pos: vec2<i32>) -> vec4<f32> {
    let mx=axis_address(info.w,0u);let my=axis_address(info.w,1u);
    if (mx==4.0 && (pos.x<0 || pos.x>=i32(info.y))) || (my==4.0 && (pos.y<0 || pos.y>=i32(info.z))) {return vec4<f32>(0.0);}
    let x=addressed(pos.x,i32(info.y),mx);let y=addressed(pos.y,i32(info.z),my);
    return atlas_vector(u32(info.x)+y*u32(info.y)+x);
}
fn sample_level(info: vec4<f32>, coords: vec2<f32>, mapping: vec4<f32>) -> vec4<f32> {
    if !covered(info,coords,mapping) {return vec4<f32>(0.0);}
    var uv=coords*mapping.xy+mapping.zw;
    if info.w<4.0 {
        if info.w<1.5 {uv=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0));} else {
            var period=1.0;if info.w>2.5 {period=2.0;}
            uv=uv-floor(uv/period)*period;
        }
    } else {
        uv=vec2<f32>(texture_phase(uv.x,axis_address(info.w,0u)),texture_phase(uv.y,axis_address(info.w,1u)));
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
// Scalar material maps are raw RGBA = roughness, metallic, occlusion,
// height. The fourth channel is NOT alpha. Dividing the first three
// by height creates unbounded AO/light at dark cavities.
fn sample_numeric_maps(info:vec4<f32>,uv:vec2<f32>,mapping:vec4<f32>,lod:f32)->vec4<f32> {
    let low=u32(floor(lod));let high=u32(ceil(lod));
    return mix(sample_level(level_info(info,low),uv,mapping),sample_level(level_info(info,high),uv,mapping),fract(lod));
}
// Clean-room metric height differential. The existing raw scalar atlas's
// fourth channel is Height; never unpremultiply or convert to stored RGB.
fn surface_bump_normal(n:vec3<f32>,geo:vec3<f32>,du:vec3<f32>,dv:vec3<f32>,info:vec4<f32>,uv:vec2<f32>,mapping:vec4<f32>,lod:f32,settings:vec3<f32>,realized:vec2<f32>)->vec3<f32>{
    if settings.x==0.0||settings.y<=0.0||info.w<=0.0{return n;}
    let size=level_info(info,u32(floor(lod))).yz;
    let delta=settings.z*0.5/max(size,vec2<f32>(1.0));
    let q=uv*mapping.xy+mapping.zw;
    let identity=vec4<f32>(1.0,1.0,0.0,0.0);
    let x=vec2<f32>(delta.x,0.0);let y=vec2<f32>(0.0,delta.y);
    var dh=vec2<f32>(sample_numeric_maps(info,q+x,identity,lod).w-sample_numeric_maps(info,q-x,identity,lod).w,
                     sample_numeric_maps(info,q+y,identity,lod).w-sample_numeric_maps(info,q-y,identity,lod).w)/(2.0*delta);
    // The geometry's actual welded/tapered normalized Height slope has
    // already been materialized. Add only the unresolved map gradient.
    if any(realized!=vec2<f32>(0.0)){dh-=realized;}
    if all(dh==vec2<f32>(0.0)){return n;}
    let base=unit(n);
    let a=cross(dv,base);let b=cross(base,du);let det=dot(du,a);
    let limit=length(du)*length(dv)*1e-8;
    if abs(det)<=max(limit,1e-12){return n;}
    let g=(dh.x*a+dh.y*b)/det;
    let v=base-settings.x*g;
    if length(v)<=1e-12{return n;}
    let bumped=unit(v);let result=unit(mix(base,bumped,settings.y));
    if dot(result,geo)*dot(base,geo)<=0.0{return n;}
    return result;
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
        rgb+=atlas_vector(offset+iy*w+ix).rgb*weight;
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
    let r=max(roughness,0.08);let a2=r*r*r*r;
    // For narrow, bright GGX peaks, 1 - nh*nh loses significant digits in
    // f32 near alignment. The squared cross product is sin(theta)^2 for
    // these unit vectors and computes the same denominator without subtracting
    // two nearly equal values. Keep the clamped back-facing case unchanged.
    let perpendicular=cross(n,h);
    let den=select(1.0,dot(perpendicular,perpendicular)+nh*nh*a2,nh>0.0);
    let d=a2/(3.14159265359*den*den);
    let gv=2.0*nv/(nv+sqrt(a2+(1.0-a2)*nv*nv));let gl=2.0*nl/(nl+sqrt(a2+(1.0-a2)*nl*nl));
    let spec=d*gv*gl/max(4.0*nv*nl,1e-12);let f=fresnel(color,metal,ior,vh);
    return ((vec3<f32>(1.0)-f)*(1.0-metal)*color/3.14159265359+f*spec)*nl;
}
fn edge(a: vec2<f32>, b: vec2<f32>, p: vec2<f32>) -> f32 {
    return (b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
}
fn unit(v: vec3<f32>) -> vec3<f32> { return v / max(length(v), 1e-12); }
// Nearest opaque ray distance using the same BVH. Keep the legacy
// boolean shadow path intact; distance queries support finite falloff and
// are the foundation for subsequent actual ray-hit shading.
fn triangle_distance_at(base:u32,point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32)->f32 {
    let origin=vector(base,0u).xyz;
    let e1=vector(base,1u).xyz-origin;
    let e2=vector(base,2u).xyz-origin;
    let h=cross(direction,e2);let det=dot(e1,h);
    if abs(det)<1e-9 {return limit;}
    let delta=point-origin;
    let u=dot(delta,h)/det;
    if u<0.0 || u>1.0 {return limit;}
    let q=cross(delta,e1);let v=dot(direction,q)/det;
    if v<0.0 || u+v>1.0 {return limit;}
    let distance=dot(e2,q)/det;
    if distance>bias && distance<limit-bias {return distance;}
    return limit;
}
fn ray_triangle_distance(index:u32,point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32)->f32 {
    return triangle_distance_at(data[6]+index*12u,point,direction,limit,bias);
}
// Exact ordered AO and secondary slab vectorization. The legacy BVH and leaf
// order are retained because the previous-nearest bias is order dependent.
// Each axis still performs original f32 division (never reciprocal multiply).
fn ao_ordered_bounds_hit(base:u32,point:vec3<f32>,safe_direction:vec3<f32>,parallel:vec3<bool>,limit:f32)->bool {
    let lo=vector(base,0u).xyz;
    let hi=vector(base,1u).xyz;
    let outside=vec3<bool>(point.x<lo.x||point.x>hi.x,point.y<lo.y||point.y>hi.y,point.z<lo.z||point.z>hi.z);
    if any(select(vec3<bool>(false),outside,parallel)){return false;}
    let a=(lo-point)/safe_direction;
    let b=(hi-point)/safe_direction;
    let entry=select(min(a,b),vec3<f32>(0.0),parallel);
    let exit=select(max(a,b),vec3<f32>(limit),parallel);
    let near=max(max(max(0.0,entry.x),entry.y),entry.z);
    let far=min(min(min(limit,exit.x),exit.y),exit.z);
    return near<=far;
}
fn nearest_opaque_distance(point:vec3<f32>,direction:vec3<f32>,limit:f32,bias:f32)->f32 {
    var nearest=limit;
    let count=opaque_shadow_count();
    if (data[7]&0x20000000u)==0u {
        for(var i=0u;i<count;i+=1u) {
            nearest=ray_triangle_distance(i,point,direction,nearest,bias);
        }
        return nearest;
    }
    // Parallel axis flags and nonzero divisor are invariant for this entire
    // ray; nonfinite arithmetic retains the original scalar predicate.
    let parallel=direction==vec3<f32>(0.0);
    let safe_direction=select(direction,vec3<f32>(1.0),parallel);
    let finite=all(abs(direction)<=vec3<f32>(3.402823466e38))&&all(abs(point)<=vec3<f32>(3.402823466e38));
    let tree=shadow_records_end();
    let nodes=data[tree+3u];
    var node=0u;
    while node<nodes {
        let base=tree+node*12u;
        var hit=false;
        if finite {hit=ao_ordered_bounds_hit(base,point,safe_direction,parallel,nearest);}
        else {hit=shadow_bounds_hit(base,point,direction,nearest);}
        if !hit {node=data[base+3u];continue;}
        let first=data[base+7u];let leaf=data[base+8u];
        for(var i=0u;i<leaf;i+=1u){nearest=ray_triangle_distance(first+i,point,direction,nearest,bias);}
        node+=1u;
    }
    return nearest;
}
fn ao_phase(point:vec3<f32>)->f32 {
    let cell=vec3<i32>(floor(point));
    var h=(bitcast<u32>(cell.x)*73856093u)^(bitcast<u32>(cell.y)*19349663u)^(bitcast<u32>(cell.z)*83492791u);
    h^=h>>16u;
    h*=0x7feb352du;
    h^=h>>15u;
    return f32(h&0x00ffffffu)*(6.28318530718/16777216.0);
}
// World-space finite-radius visibility, not screen-space darkening. Uses the
// same real opaque geometry acceleration as direct shadow rays, independent
// of light count. Only ambient/diffuse environment contribute through AO.
fn ambient_visibility(point:vec3<f32>,normal:vec3<f32>,radius:f32,count:u32)->f32 {
    if radius<=0.0 || count==0u || (opaque_shadow_count())==0u {return 1.0;}
    let n=unit(normal);
    let axis=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
    let t=unit(cross(axis,n)); let b=cross(n,t);
    let bias=max(radius*0.0002,0.005);
    var visible=0.0;
    let phase=ao_phase(point);
    for(var i=0u;i<count;i+=1u){
        let q=(f32(i)+0.5)/f32(count);
        let angle=phase+f32(i)*2.39996323;
        let r=sqrt(q);
        let d=unit(t*cos(angle)*r+b*sin(angle)*r+n*sqrt(1.0-q));
        let hit=nearest_opaque_distance(point+n*bias,d,radius,bias);
        let proximity=clamp(1.0-hit/radius,0.0,1.0);
        visible+=1.0-proximity*proximity;
    }
    return visible/f32(count);
}
fn triangle_vector(base: u32, index: u32) -> vec4<f32> {
    if index>=23u && index<=57u { return vector(data[base+1u],index-23u); }
    switch index {
        case 8u: { return vector(data[base], 0u); }
        case 9u: { return vector(data[base], 1u); }
        case 18u: { return vector(data[base], 2u); }
        case 19u: { return vector(data[base], 3u); }
        case 20u: { return vector(data[base], 4u); }
        case 58u: { return vector(data[base], 5u); }
        case 59u: { return vector(data[base], 6u); }
        case 60u: { return vector(data[base], 7u); }
        case 61u: { return vector(data[base], 8u); }
        case 69u: { return vector(data[base], 9u); }
        case 0u: { return vector(base+4u, 0u); }
        case 1u: { return vector(base+4u, 1u); }
        case 2u: { return vector(base+4u, 2u); }
        case 3u: { return vector(base+4u, 3u); }
        case 4u: { return vector(base+4u, 4u); }
        case 5u: { return vector(base+4u, 5u); }
        case 6u: { return vector(base+4u, 6u); }
        case 7u: { return vector(base+4u, 7u); }
        case 10u: { return vector(base+4u, 8u); }
        case 11u: { return vector(base+4u, 9u); }
        case 12u: { return vector(base+4u, 10u); }
        case 13u: { return vector(base+4u, 11u); }
        case 14u: { return vector(base+4u, 12u); }
        case 15u: { return vector(base+4u, 13u); }
        case 16u: { return vector(base+4u, 14u); }
        case 17u: { return vector(base+4u, 15u); }
        case 21u: { return vector(base+4u, 16u); }
        case 22u: { return vector(base+4u, 17u); }
        case 62u: { return vector(base+4u, 18u); }
        case 63u: { return vector(base+4u, 19u); }
        case 64u: { return vector(base+4u, 20u); }
        case 65u: { return vector(base+4u, 21u); }
        case 66u: { return vector(base+4u, 22u); }
        case 67u: { return vector(base+4u, 23u); }
        case 68u: { return vector(base+4u, 24u); }
        case 70u: { return vector(base+4u, 25u); }
        case 71u: { return vector(base+4u, 26u); }
        default: { return vec4<f32>(0.0); }
    }
}
// Sharp, single-bounce reflection against unprojected opaque scene geometry.
// The nearest-hit traversal keeps each face's associated material; off-screen
// objects participate. Unsupported mapped hits do not reveal a farther hit.
fn secondary_response(color:vec3<f32>,n:vec3<f32>,view:vec3<f32>,direction:vec3<f32>,params:vec4<f32>,pbr:bool)->vec3<f32> {
    if pbr {return brdf(color,n,view,direction,params.x,params.y,params.z);}
    let diffuse=max(dot(n,direction),0.0);
    let exponent=2.0/max(params.x,0.04)/max(params.x,0.04)-2.0;
    var spec=0.0;
    if diffuse>0.0 {
        var power=1.0;
        if exponent>0.0 {power=pow(max(dot(n,unit(view+direction)),0.0),exponent);}
        spec=params.w*power;
    }
    return color*diffuse+vec3<f32>(spec);
}
// A one-sided rectangle emits constant radiance. Sample its physical surface,
// including both projected area and finite visibility for each sample.
struct RectSample { position:vec3<f32>, weight:f32 }
fn area_count(slot:u32)->u32 {return u32(bitcast<f32>(data[data[3]-64u+8u*slot+3u]));}
fn area_sample(slot:u32,center:vec3<f32>,point:vec3<f32>,i:u32)->RectSample {
    let start=data[3]-64u+8u*slot;
    let u=vector(start,0u);let basis_v=vector(start,1u);let v=basis_v.xyz;
    let side=u32(round(sqrt(u.w)));
    var uv=(vec2<f32>(f32(i%side),f32(i/side))+vec2<f32>(0.5))/f32(side)-vec2<f32>(0.5);
    let disk=basis_v.w>0.5;
    if disk && any(uv!=vec2<f32>(0.0)){
        var radius=0.0;var angle=0.0;
        if abs(uv.x)>abs(uv.y){radius=uv.x;angle=0.7853981633974483*uv.y/uv.x;}
        else{radius=uv.y;angle=1.5707963267948966-0.7853981633974483*uv.x/uv.y;}
        uv=radius*vec2<f32>(cos(angle),sin(angle));
    }
    let position=center+u.xyz*uv.x+v*uv.y;
    let delta=position-point;
    var projected=max(dot(cross(u.xyz,v),unit(delta)),0.0);
    if disk {projected*=0.7853981633974483;}
    return RectSample(position,projected/(u.w*max(dot(delta,delta),1e-8)));
}
fn area_response(slot:u32,center:vec3<f32>,settings:vec4<f32>,point:vec3<f32>,color:vec3<f32>,n:vec3<f32>,view:vec3<f32>,params:vec4<f32>,pbr:bool)->vec3<f32> {
    var sum=vec3<f32>(0.0);
    for(var j=0u;j<area_count(slot);j++){
        let s=area_sample(slot,center,point,j);
        let l=unit(s.position-point);
        if s.weight<=0.0 || dot(n,l)<=0.0 {continue;}
        let visibility=shadow_transport(point,vec4<f32>(s.position,1.0),settings);
        sum+=s.weight*visibility*secondary_response(color,n,view,l,params,pbr);
    }
    return sum;
}
fn area_obscured(slot:u32,center:vec3<f32>,settings:vec4<f32>,point:vec3<f32>)->f32 {
    var total=0.0;var blocked_weight=0.0;
    for(var j=0u;j<area_count(slot);j++){
        let s=area_sample(slot,center,point,j);
        if s.weight<=0.0 {continue;}
        let vis=shadow_transport(point,vec4<f32>(s.position,1.0),settings);
        total+=s.weight;blocked_weight+=s.weight*(1.0-max(vis.r,max(vis.g,vis.b)));
    }
    if total<=0.0 {return 0.0;}
    return blocked_weight/total;
}
struct SceneRayHit {record:u32,distance:f32}
fn scene_ray_closest(origin:vec3<f32>,direction:vec3<f32>,shell:u32)->SceneRayHit {
    let section=data[data[3]+3u];
    if section==0u {return SceneRayHit(0u,0.0);}
    let tree=data[section+1u];
    let nodes=data[tree+3u];
    // Shared exact slab predicate already qualified on native AO. Secondary
    // ray IDs, near bias, dielectric shell filtering and traversal order
    // must remain unchanged. Prepare only ray-invariant axis flags here.
    let parallel=direction==vec3<f32>(0.0);
    let safe_direction=select(direction,vec3<f32>(1.0),parallel);
    let finite=all(abs(direction)<=vec3<f32>(3.402823466e38))&&all(abs(origin)<=vec3<f32>(3.402823466e38));
    var nearest=1e12;
    var hit=0u;
    var node=0u;
    while node<nodes {
        let branch=tree+node*12u;
        var overlaps=false;
        if finite {overlaps=ao_ordered_bounds_hit(branch,origin,safe_direction,parallel,nearest);}
        else {overlaps=shadow_bounds_hit(branch,origin,direction,nearest);}
        if !overlaps {node=data[branch+3u];continue;}
        let first=data[branch+7u];
        let count=data[branch+8u];
        for(var i=0u;i<count;i+=1u){
            let record=section+4u+(first+i)*40u;
            // Ordinary secondary radiance retains prior opaque-hit semantics.
            // A shell query intersects only the current exact dielectric.
            let object_id=u32(abs(vector(record,6u).w));
            if object_id!=shell && !(shell==0u && object_id>=65536u) {continue;}
            let distance=triangle_distance_at(record,origin,direction,nearest,0.01);
            if distance<nearest {nearest=distance;hit=record;}
        }
        node+=1u;
    }
    return SceneRayHit(hit,nearest);
}
// Index-matched homogeneous single scattering. The incident segment ends
// at this primitive's boundary (or at an emitter inside it).
fn medium_segment(p:vec3<f32>,shell:u32,sigma:vec3<f32>,emitter:vec4<f32>,settings:vec4<f32>)->vec3<f32>{
    var delta=emitter.xyz;
    if emitter.w>0.0 {delta-=p;}
    let incoming=unit(delta);
    let boundary=scene_ray_closest(p,incoming,shell);
    if boundary.record==0u {return vec3<f32>(0.0);}
    if emitter.w>0.0 && length(delta)<=boundary.distance {return exp(-sigma*length(delta));}
    return exp(-sigma*boundary.distance)*shadow_transport(p+incoming*(boundary.distance+0.025),emitter,settings);
}
fn single_scatter(base:u32,point:vec3<f32>,view:vec3<f32>,shell:u32,radius:vec3<f32>,albedo:vec3<f32>,receiver:u32)->vec3<f32>{
    let far_hit=scene_ray_closest(point,-view,shell);
    if far_hit.record==0u {return vec3<f32>(0.0);}
    let count=max(1u,u32(triangle_vector(base,53u).w));
    let sigma=vec3<f32>(1.0)/radius;
    let span=min(far_hit.distance,10.0*max(radius.x,max(radius.y,radius.z)));
    var accumulated=vec3<f32>(0.0);
    for(var j=0u;j<count;j++){
        let lo=f32(j)/f32(count);
        let hi=f32(j+1u)/f32(count);
        let t=0.5*span*(lo*lo+hi*hi);
        let ds=span*(hi*hi-lo*lo);
        let p=point-view*t;
        var incident=vec3<f32>(0.0);
        for(var k=0u;k<2u;k++){
            let slot=10u+11u*k;
            let light=triangle_vector(base,slot);
            if light.w>0.0 {
                let incoming=vec4<f32>(triangle_vector(base,slot+1u).xyz,0.0);
                incident+=light.xyz*light.w*medium_segment(p,shell,sigma,incoming,vec4<f32>(0.0));
            }
        }
        for(var i=0u;i<u32(triangle_vector(base,23u).x);i++){
            if !receiver_has_light(receiver,i){continue;}
            let slot=24u+i*3u;
            var emitter=triangle_vector(base,slot);
            let light=triangle_vector(base,slot+1u);
            let settings=triangle_vector(base,slot+2u);
            var attenuation=1.0;
            if emitter.w>2.5 {
                let cells=area_count(i);
                let cell=area_sample(i,emitter.xyz,p,(j*7u)%cells);
                emitter=vec4<f32>(cell.position,1.0);
                attenuation=cell.weight*f32(cells);
            }else if emitter.w>0.0 {
                let delta=emitter.xyz-p;
                attenuation=settings.x*settings.x/max(dot(delta,delta),settings.x*settings.x*0.0001);
                if emitter.w>1.5 {attenuation*=spot_beam(i,delta);}
            }
            if attenuation>0.0 {incident+=light.xyz*light.w*attenuation*medium_segment(p,shell,sigma,emitter,settings);}
        }
        accumulated+=incident*exp(-sigma*t)*sigma*ds;
    }
    return albedo*accumulated*0.07957747154594767;
}
// Object-local image projection; packed source normals are independent of
// camera orientation and world-space instance transforms.
fn tri_normal(p:f32)->vec3<f32>{
    let q=u32(p);
    var xy=vec2<f32>(f32(q&4095u),f32(q>>12u))*(2.0/4095.0)-1.0;
    let z=1.0-abs(xy.x)-abs(xy.y);
    if z<0.0 {xy=(1.0-abs(xy.yx))*select(vec2<f32>(-1.0),vec2<f32>(1.0),xy>=vec2<f32>(0.0));}
    return unit(vec3<f32>(xy,z));
}
fn tri_sample(info:vec4<f32>,mapping:vec4<f32>,p:vec3<f32>,n:vec3<f32>,numeric:bool)->vec4<f32>{
    var source=info;
    if source.w>=320.0 {source.w-=320.0;} else if source.w>=256.0 {source.w-=256.0;}
    let a=n*n;let b=a*a;let w=select(vec3<f32>(0.0,0.0,1.0),b/max(b.x+b.y+b.z,1e-12),b.x+b.y+b.z>1e-12);
    let signs=select(vec3<f32>(-1.0),vec3<f32>(1.0),n>=vec3<f32>(0.0));
    var uv=array<vec2<f32>,3>(vec2<f32>(-signs.x*p.z,p.y)*0.5+0.5,vec2<f32>(p.x,-signs.y*p.z)*0.5+0.5,vec2<f32>(signs.z*p.x,p.y)*0.5+0.5);
    var result=vec4<f32>(0.0);
    for(var i=0u;i<3u;i+=1u){
        if w[i]>0.0{
            if numeric{result+=w[i]*sample_numeric_maps(source,uv[i],mapping,0.0);}
            else{result+=w[i]*sample_image(source,uv[i],mapping,0.0);}
        }
    }
    return result;
}

// Metric derivative of the complete blended object-space Height field,
// including changing projection weights. Source local derivatives remain
// distinct from actual deformed world edges. Realized Height is subtracted.
fn tri_bump_slope(info:vec4<f32>, mapping:vec4<f32>,p:vec3<f32>,raw:vec3<f32>,ep:vec3<f32>,en:vec3<f32>,width:f32)->f32{
    let texel_rate=max(info.y*abs(mapping.x),info.z*abs(mapping.y));
    let rate=max(abs(ep.x),max(abs(ep.y),abs(ep.z)))*0.5*texel_rate;
    let step=clamp(0.5*width/max(rate,1e-6),1e-5,0.5);
    return (tri_sample(info,mapping,p+step*ep,raw+step*en,true).w-tri_sample(info,mapping,p-step*ep,raw-step*en,true).w)/(2.0*step);
}
fn tri_bump_metric(n:vec3<f32>,geo:vec3<f32>,du:vec3<f32>,dv:vec3<f32>,p:vec3<f32>,raw:vec3<f32>,eu:vec3<f32>,ev:vec3<f32>,nu:vec3<f32>,nv:vec3<f32>,info:vec4<f32>,mapping:vec4<f32>,settings:vec3<f32>,realized:vec3<f32>)->vec3<f32>{
    if settings.x==0.0||settings.y<=0.0||info.w<=0.0{return n;}
    let dh=vec2<f32>(tri_bump_slope(info,mapping,p,raw,eu,nu,settings.z),tri_bump_slope(info,mapping,p,raw,ev,nv,settings.z))-(realized.yz-vec2<f32>(realized.x));
    if all(dh==vec2<f32>(0.0)){return n;}
    let base=unit(n);let a=cross(dv,base);let b=cross(base,du);let det=dot(du,a);
    if abs(det)<=max(length(du)*length(dv)*1e-8,1e-12){return n;}
    let v=base-settings.x*(dh.x*a+dh.y*b)/det;
    if length(v)<=1e-12{return n;}
    let result=unit(mix(base,unit(v),settings.y));
    if dot(result,geo)*dot(base,geo)<=0.0{return n;}
    return result;
}
// Same source projection and atlas addressing as color/Height, but the
// numeric sample is a tangent slope. Blend signed local gradients then
// transform through the true affine normal matrix, not RGB averaging.
fn tri_perturb(info:vec4<f32>,mapping:vec4<f32>,p:vec3<f32>,source:vec3<f32>,world:vec3<f32>,b0:vec3<f32>,b1:vec3<f32>,b2:vec3<f32>)->vec3<f32>{
    let n=unit(world);
    let local=unit(vec3<f32>(dot(n,b0),dot(n,b1),dot(n,b2)));
    let a=source*source;let b=a*a;
    let weights=select(vec3<f32>(0.0,0.0,1.0),b/max(b.x+b.y+b.z,1e-12),b.x+b.y+b.z>1e-12);
    let s=select(vec3<f32>(-1.0),vec3<f32>(1.0),source>=vec3<f32>(0.0));
    let scale_sign=select(vec2<f32>(-1.0),vec2<f32>(1.0),mapping.xy>=vec2<f32>(0.0));
    var uv=array<vec2<f32>,3>(vec2<f32>(-s.x*p.z,p.y)*0.5+0.5,vec2<f32>(p.x,-s.y*p.z)*0.5+0.5,vec2<f32>(s.z*p.x,p.y)*0.5+0.5);
    var gradient=vec3<f32>(0.0);
    for(var i=0u;i<3u;i+=1u){
        if weights[i]>0.0 {
            let sample=sample_image(info,uv[i],mapping,0.0);
            // Rendered graph Normal branches can be empty. Direct legacy numeric
            // still uploads have alpha=1, so their original path stays exact.
            if sample.a<=1e-8 {continue;}
            let m=sample.rgb*2.0-1.0;
            let q=m.xy/max(m.z,0.1)*weights[i]*scale_sign;
            var g=vec3<f32>(s.z*q.x,q.y,0.0);
            if i==0u{g=vec3<f32>(0.0,q.y,-s.x*q.x);}
            if i==1u{g=vec3<f32>(q.x,0.0,-s.y*q.y);}
            gradient+=g;
        }
    }
    if dot(gradient,gradient)<=1e-18{return world;}
    let side=select(-1.0,1.0,dot(local,source)>=0.0);
    let q=unit(local+side*(gradient-local*dot(gradient,local)));
    let c0=cross(b1,b2);let c1=cross(b2,b0);let c2=cross(b0,b1);
    let det=select(-1.0,1.0,dot(b0,c0)>=0.0);
    return unit(det*(q.x*c0+q.y*c1+q.z*c2));
}
struct LitVertex {
    radiance:vec4<f32>,
    point:vec3<f32>,
    normal:vec3<f32>,
    diffuse:vec3<f32>,
    geometric:vec3<f32>,
    view:vec3<f32>,
    color:vec3<f32>,
    optics:vec2<f32>,
    pbr:bool,
}
fn lit_vertex(base:u32,origin:vec3<f32>,direction:vec3<f32>)->LitVertex {
    let ray=scene_ray_closest(origin,direction,0u);
    let hit=ray.record;
    if hit==0u {return LitVertex();}
    let nearest=ray.distance;
    let material=vector(hit,3u);
    if material.w<=0.0 {return LitVertex();}
    let receiver=u32(material.w)-1u;
    let secondary_point=origin+nearest*direction;
    let p0=vector(hit,0u).xyz;let p1=vector(hit,1u).xyz;let p2=vector(hit,2u).xyz;
    let geometric_normal=unit(cross(p1-p0,p2-p0));
    let oriented_geo=select(geometric_normal,-geometric_normal,dot(geometric_normal,-direction)<0.0);
    var hit_normal=oriented_geo;
    var texel=vec3<f32>(1.0);
    let texture=vector(hit,7u);
    let tri=texture.w>=256.0&&texture.w<384.0;
    let mapped=texture.w>=512.0&&texture.w<576.0;
    var tri_numeric=vec4<f32>(vector(hit,9u).xy,1.0,1.0);
    var optical=vec4<f32>(1.0);
    var has_optical=false;
    if tri {
        let e0=p1-p0;let e1=p2-p0;let delta=secondary_point-p0;
        let d00=dot(e0,e0);let d01=dot(e0,e1);let d11=dot(e1,e1);
        let d20=dot(delta,e0);let d21=dot(delta,e1);let det=d00*d11-d01*d01;
        if abs(det)>1e-12 {
            let u=(d11*d20-d01*d21)/det;let v=(d00*d21-d01*d20)/det;
            let aux=hit+data[hit+16u];
            let a=vector(aux,0u);let b=vector(aux,1u);let c=vector(aux,2u);
            let local=a.xyz*(1.0-u-v)+b.xyz*u+c.xyz*v;
            let normal=unit(tri_normal(a.w)*(1.0-u-v)+tri_normal(b.w)*u+tri_normal(c.w)*v);
            texel=tri_sample(texture,vector(hit,8u),local,normal,false).rgb;
            let numeric=vector(aux,3u);
            if numeric.w>0.0 {tri_numeric=tri_sample(numeric,vector(hit,8u),local,normal,true);}
            if u32(abs(vector(hit,6u).w))>=65536u {
                let profile_index=select(4u,8u,texture.w>=320.0);
                if vector(aux,profile_index).w<0.0 {has_optical=true;optical=tri_sample(vector(aux,profile_index+1u),vector(hit,8u),local,normal,true);}
            }
            let cavity=vector(hit,4u).y;if cavity>0.0{tri_numeric.z=1.0-(cavity-1.0)*(1.0-tri_numeric.z);}
            if (bitcast<u32>(vector(hit,6u).w)&0x80000000u)!=0u {
                hit_normal=unit(ray_oct_decode(data[hit+3u])*(1.0-u-v)+ray_oct_decode(data[hit+7u])*u+ray_oct_decode(data[hit+11u])*v);
                hit_normal=select(hit_normal,-hit_normal,dot(hit_normal,-direction)<0.0);
            }
            if texture.w>=320.0 {
                hit_normal=tri_perturb(vector(aux,4u),vector(hit,8u),local,normal,hit_normal,vector(aux,5u).xyz,vector(aux,6u).xyz,vector(aux,7u).xyz);
                hit_normal=select(hit_normal,-hit_normal,dot(hit_normal,-direction)<0.0);
            }
            if data[hit+18u]!=0u{
                let index=select(4u,8u,texture.w>=320.0);
                let na=tri_normal(a.w);let nb=tri_normal(b.w);let nc=tri_normal(c.w);
                let raw=na*(1.0-u-v)+nb*u+nc*v;
                hit_normal=tri_bump_metric(hit_normal,oriented_geo,p1-p0,p2-p0,local,raw,b.xyz-a.xyz,c.xyz-a.xyz,nb-na,nc-na,numeric,vector(hit,8u),vector(aux,index).xyz,vector(aux,index+1u).xyz);
                hit_normal=select(hit_normal,-hit_normal,dot(hit_normal,-direction)<0.0);
            }
        }
    } else if mapped {
        let e0=p1-p0;let e1=p2-p0;let delta=secondary_point-p0;
        let d00=dot(e0,e0);let d01=dot(e0,e1);let d11=dot(e1,e1);
        let d20=dot(delta,e0);let d21=dot(delta,e1);let det=d00*d11-d01*d01;
        if abs(det)>1e-12 {
            let u=(d11*d20-d01*d21)/det;let v=(d00*d21-d01*d20)/det;
            let corners=vector(hit,5u);let uv=corners.xy*(1.0-u-v)+corners.zw*u+vector(hit,6u).xy*v;
            let aux=hit+data[hit+16u];let mapping=vector(hit,8u);
            var base_map=texture;base_map.w-=512.0;
            if base_map.w>0.0{texel=sample_image(base_map,uv,mapping,0.0).rgb;}
            let numeric=vector(aux,1u);
            if numeric.w>0.0&&covered(numeric,uv,mapping){tri_numeric=sample_numeric_maps(numeric,uv,mapping,0.0);}
            if u32(abs(vector(hit,6u).w))>=65536u&&vector(aux,5u).w<0.0 {
                has_optical=true;let info=vector(aux,6u);if covered(info,uv,mapping){optical=sample_numeric_maps(info,uv,mapping,0.0);}
            }
            let normal_map=vector(aux,0u);let extra=vector(aux,2u);
            if extra.x>0.0{tri_numeric.z=1.0-(extra.x-1.0)*(1.0-tri_numeric.z);}
            if (bitcast<u32>(vector(hit,6u).w)&0x80000000u)!=0u{
                hit_normal=unit(ray_oct_decode(data[hit+3u])*(1.0-u-v)+ray_oct_decode(data[hit+7u])*u+ray_oct_decode(data[hit+11u])*v);
            }
            if extra.y>0.0&&normal_map.w>0.0&&covered(normal_map,uv,mapping){
                let t0=vector(aux,3u).xyz;let b0=vector(aux,4u).xyz;
                let axis=t0-hit_normal*dot(hit_normal,t0);
                if length(axis)>1e-10{
                    let tangent=unit(axis);let cross_b=cross(hit_normal,tangent);
                    let bitangent=cross_b*select(1.0,-1.0,dot(cross_b,b0)<0.0);
                    let texel=sample_image(normal_map,uv,mapping,0.0);let q=select(vec3<f32>(0.0,0.0,1.0),texel.rgb*2.0-vec3<f32>(1.0),texel.a>1e-8);
                    hit_normal=unit(tangent*q.x+bitangent*q.y+hit_normal*q.z);
                }
            }
            if extra.z!=0.0&&extra.y>0.0&&numeric.w>0.0{
                let t=vector(aux,3u);let b=vector(aux,4u);
                var residual=vec2<f32>(0.0);if b.w>0.0{residual=vector(aux,5u).xy;}
                hit_normal=surface_bump_normal(hit_normal,geometric_normal,t.xyz,b.xyz,numeric,uv,mapping,0.0,vec3<f32>(extra.z,extra.w,t.w),residual);
            }
            hit_normal=select(hit_normal,-hit_normal,dot(hit_normal,-direction)<0.0);
        }
    } else if texture.w>0.0 {
        // Evaluate the actual hit barycentrics in world-space, including
        // source UVs and the same atlas addressing as the projected mesh.
        let e0=p1-p0;let e1=p2-p0;let delta=secondary_point-p0;
        let d00=dot(e0,e0);let d01=dot(e0,e1);let d11=dot(e1,e1);
        let d20=dot(delta,e0);let d21=dot(delta,e1);
        let det=d00*d11-d01*d01;
        if abs(det)>1e-12 {
            let u=(d11*d20-d01*d21)/det;let v=(d00*d21-d01*d20)/det;
            let corners=vector(hit,5u);
            let uv=corners.xy*(1.0-u-v)+corners.zw*u+vector(hit,6u).xy*v;
            texel=sample_image(texture,uv,vector(hit,8u),0.0).rgb;
        }
    }
    var field_roughness=vector(hit,9u).x;
    if texture.w<0.0 {
        let e0=p1-p0;let e1=p2-p0;let delta=secondary_point-p0;
        let d00=dot(e0,e0);let d01=dot(e0,e1);let d11=dot(e1,e1);
        let d20=dot(delta,e0);let d21=dot(delta,e1);let det=d00*d11-d01*d01;
        if abs(det)>1e-12 {
            let u=(d11*d20-d01*d21)/det;let v=(d00*d21-d01*d20)/det;
            let a=vector(hit,5u);let b=vector(hit,6u);
            let l0=a.xyz;let l1=vec3<f32>(a.w,b.xy);let l2=texture.xyz;
            // The existing signed shell word is -0.0 for a non-dielectric
            // field with authored corner normals, +0.0 for a flat face.
            if bitcast<u32>(b.w)==0x80000000u {
                hit_normal=unit(ray_oct_decode(data[hit+3u])*(1.0-u-v)+ray_oct_decode(data[hit+7u])*u+ray_oct_decode(data[hit+11u])*v);
                hit_normal=select(hit_normal,-hit_normal,dot(hit_normal,-direction)<0.0);
            }
            let f=vector(hit,8u);let sample=object_field(l0*(1.0-u-v)+l1*u+l2*v,f.x,u32(-texture.w-1.0));
            let centered=2.0*sample.x-1.0;
            texel*=1.0+centered*f.y;
            field_roughness=clamp(field_roughness+centered*f.z,0.0,1.0);
            hit_normal=object_field_normal(hit_normal,e0,e1,l1-l0,l2-l0,sample.yzw,f.w);
        }
    }
    var color=material.xyz*texel;
    let shell=u32(abs(vector(hit,6u).w));
    var scattered=vec3<f32>(0.0);
    if shell>=65536u {
        var profile=vector(hit,8u);
        if tri||mapped {
            let aux=hit+data[hit+16u];
            var index=5u;
            if tri {index=select(4u,8u,texture.w>=320.0);}
            profile=vector(aux,index);
        }
        var scatter_weight=profile.w*(1.0-select(vector(hit,9u).y,tri_numeric.y,tri||mapped));
        var scatter_color=color;
        if has_optical {scatter_weight=abs(scatter_weight)*optical.a;scatter_color*=optical.rgb;}
        if scatter_weight>0.0 {scattered=scatter_weight*single_scatter(base,secondary_point,-direction,shell,profile.xyz,scatter_color,receiver);}
        color*=1.0-scatter_weight;
    }
    let pbr=vector(hit,6u).z>0.0;
    var params=vector(hit,9u);params.x=field_roughness;
    if tri||mapped {params.x=tri_numeric.x;params.y=tri_numeric.y;}
    let hit_view=-direction;
    var diffuse_color=color;
    if pbr {diffuse_color=(vec3<f32>(1.0)-fresnel(color,params.y,params.z,abs(dot(hit_normal,hit_view))))*(1.0-params.y)*color;}
    let key=triangle_vector(base,10u);
    let keydir=triangle_vector(base,11u);
    var rgb=diffuse_color*keydir.w*tri_numeric.z+key.xyz*key.w*secondary_response(color,hit_normal,hit_view,unit(keydir.xyz),params,pbr);
    let fill=triangle_vector(base,21u);
    if fill.w>0.0 {rgb+=fill.xyz*fill.w*secondary_response(color,hit_normal,hit_view,unit(triangle_vector(base,22u).xyz),params,pbr);}
    for(var i=0u;i<u32(triangle_vector(base,23u).x);i+=1u){
        if !receiver_has_light(receiver,i){continue;}
        let v=triangle_vector(base,24u+i*3u);
        let light=triangle_vector(base,25u+i*3u);
        let settings=triangle_vector(base,26u+i*3u);
        if v.w>2.5 {
            rgb+=light.xyz*light.w*area_response(i,v.xyz,settings,secondary_point,color,hit_normal,hit_view,params,pbr);
            continue;
        }
        var delta=v.xyz;var attenuation=1.0;
        if v.w>0.0 {delta-=secondary_point;attenuation=settings.x*settings.x/max(dot(delta,delta),settings.x*settings.x*0.0001);}
        if v.w>1.5 {attenuation*=spot_beam(i,delta);if attenuation<=0.0 {continue;}}
        let cosine=max(dot(hit_normal,unit(delta)),0.0);
        if cosine>0.0 {rgb+=light.xyz*light.w*attenuation*secondary_response(color,hit_normal,hit_view,unit(delta),params,pbr)*shadow_transport(secondary_point,v,settings);}
    }
    if shell>=65536u {rgb+=scattered;}
    let q=hit_normal;
    let harmonics=array<f32,9>(0.2820947918,0.4886025119*q.y,0.4886025119*q.z,0.4886025119*q.x,1.0925484306*q.x*q.y,1.0925484306*q.y*q.z,0.3153915653*(3.0*q.z*q.z-1.0),1.0925484306*q.x*q.z,0.5462742153*(q.x*q.x-q.y*q.y));
    var irradiance=vec3<f32>(0.0);
    for(var i=0u;i<9u;i+=1u){
        var c=triangle_vector(base,48u+i).xyz;if i==0u && receiver!=0u {c=receiver_sh0(base,receiver);}
        irradiance+=c*harmonics[i];
    }
    let emission=vector(hit,4u);
    if tri||mapped {
        rgb+=diffuse_color*max(irradiance,vec3<f32>(0.0))*tri_numeric.z;
        if emission.w>0.0 {
            let aux=hit+data[hit+16u];var index=5u;
            if tri {index=select(4u,8u,texture.w>=320.0);}
            rgb+=vector(aux,index).xyz*tri_numeric.a;
        }
    }
    else {rgb+=diffuse_color*max(irradiance,vec3<f32>(0.0))+emission.xyz*select(vec3<f32>(1.0),texel,emission.w>0.0);}
    return LitVertex(vec4<f32>(rgb,1.0),secondary_point,hit_normal,diffuse_color,oriented_geo,hit_view,color,params.yz,pbr);
}
// One continuation per vertex. No branching at later diffuse hits.
// Camera, mirror and exit rays all use the same finite opaque-hit BVH.
fn diffuse_hash(x:u32)->u32 {
    var h=x;
    h=(h^(h>>16u))*0x7feb352du;
    h=(h^(h>>15u))*0x846ca68bu;
    return h^(h>>16u);
}
fn diffuse_direction(normal:vec3<f32>,seed:u32)->vec3<f32>{
    let axis=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(normal.z)>0.9);
    let t=unit(cross(axis,normal));
    let b=cross(normal,t);
    let u=(f32(diffuse_hash(seed)>>9u)+0.5)/8388608.0;
    let phi=f32(diffuse_hash(seed^0x6a09e667u)>>8u)*(6.28318530718/16777216.0);
    return normal*sqrt(1.0-u)+sqrt(u)*(t*cos(phi)+b*sin(phi));
}
fn diffuse_depth(base:u32)->u32 {
    // Zero in the spare SH lane preserves the legacy single-hit packet.
    return clamp(u32(triangle_vector(base,56u).w),1u,3u);
}
// A cosine-weighted shading-normal sample has pdf N·L/pi, exactly
// cancelling the diffuse cosine/pi term. Keep the directional half-angle F
// inside this path's weight: F(N·V) is an approximation for environment IBL,
// not the local direct BRDF integrated over actual sampled directions.
fn directional_diffuse_weight(color:vec3<f32>,n:vec3<f32>,v:vec3<f32>,l:vec3<f32>,metal:f32,ior:f32,pbr:bool)->vec3<f32>{
    if dot(n,v)<=0.0 || dot(n,l)<=0.0 {return vec3<f32>(0.0);}
    if !pbr {return color;}
    let h=unit(v+l);
    return (vec3<f32>(1.0)-fresnel(color,metal,ior,dot(v,h)))*(1.0-metal)*color;
}
fn trace_lit_path(base:u32,origin:vec3<f32>,direction:vec3<f32>,segments:u32,index:u32)->vec4<f32>{
    let first=lit_vertex(base,origin,direction);
    if segments<=1u || first.radiance.w==0.0 {return first.radiance;}
    var vertex=first;
    var sum=first.radiance.xyz;
    var throughput=vec3<f32>(1.0);
    let cell=bitcast<vec3<u32>>(floor(first.point*16.0));
    let seed=diffuse_hash(cell.x^(cell.y*73856093u)^(cell.z*19349663u)^(index*83492791u));
    if (u32(triangle_vector(base,57u).w)&1u)!=0u {
        for(var step_index=1u;step_index<min(segments,4u);step_index++){
            let outgoing=diffuse_direction(vertex.normal,seed^(step_index*0x9e3779b9u));
            // Perturbed normals are shading frames, not surface boundaries.
            // Reject rays into the geometric face and offset on its true side.
            if dot(outgoing,vertex.normal)<=0.0 || dot(outgoing,vertex.geometric)<=0.0 {break;}
            let weight=directional_diffuse_weight(vertex.color,vertex.normal,vertex.view,outgoing,vertex.optics.x,vertex.optics.y,vertex.pbr);
            throughput*=clamp(weight,vec3<f32>(0.0),vec3<f32>(1.0));
            if all(throughput==vec3<f32>(0.0)) {break;}
            vertex=lit_vertex(base,vertex.point+vertex.geometric*0.01,outgoing);
            if vertex.radiance.w==0.0 {break;}
            sum+=throughput*vertex.radiance.xyz;
        }
        return vec4<f32>(sum,1.0);
    }
    // At most three diffuse segments after a specular hit. Each cosine
    // pdf cancels the Lambert factor. Do not divide by sample count here.
    for(var step_index=1u;step_index<min(segments,4u);step_index++){
        throughput*=clamp(vertex.diffuse,vec3<f32>(0.0),vec3<f32>(1.0));
        if all(throughput==vec3<f32>(0.0)) {break;}
        let outgoing=diffuse_direction(vertex.normal,seed^(step_index*0x9e3779b9u));
        if dot(outgoing,vertex.normal)<=0.0 {break;}
        vertex=lit_vertex(base,vertex.point+vertex.normal*0.01,outgoing);
        if vertex.radiance.w==0.0 {break;}
        sum+=throughput*vertex.radiance.xyz;
    }
    return vec4<f32>(sum,1.0);
}
fn scene_ray_radiance_origin(base:u32,origin:vec3<f32>,direction:vec3<f32>)->vec4<f32>{
    // Retain Review25 specular behavior for disabled or depth-one GI.
    let depth=diffuse_depth(base);
    let segments=select(1u,1u+depth,depth>1u && triangle_vector(base,55u).w>0.0);
    return trace_lit_path(base,origin,direction,segments,0u);
}
fn scene_ray_radiance(base:u32,point:vec3<f32>,direction:vec3<f32>,geometric:vec3<f32>)->vec4<f32> {
    if dot(direction,geometric)<=0.0 {return vec4<f32>(0.0);}
    return scene_ray_radiance_origin(base,point+geometric*0.01,direction);
}
// Scrambled binary radical inverse: every power-of-two prefix covers
// its full radial interval once. The golden-angle azimuth is also nested.
// Each world-space point has its own stable digital scramble independent of
// the requested sample count; higher counts retain earlier actual directions.
fn diffuse_nested_u(point:vec3<f32>,i:u32)->f32 {
    let cell=bitcast<vec3<u32>>(floor(point));
    let scramble=diffuse_hash(cell.x^(cell.y*19349663u)^(cell.z*73856093u)^0xa511e9b3u);
    return (f32((reverseBits(i)^scramble)>>9u)+0.5)/8388608.0;
}
// Sample cos(theta)/pi. The sampling density cancels the Lambert factor.
// A miss adds no light: environment irradiance already has its own pass.
fn indirect_diffuse(base:u32,point:vec3<f32>,n:vec3<f32>,geo:vec3<f32>,count:u32)->vec3<f32>{
    let axis=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
    let t=unit(cross(axis,n));
    let b=cross(n,t);
    let phase=ao_phase(point);
    var incident=vec3<f32>(0.0);
    for(var i=0u;i<count;i++){
        var u=(f32(i)+0.5)/f32(count);
        if (u32(triangle_vector(base,57u).w)&2u)!=0u {u=diffuse_nested_u(point,i);}
        let phi=phase+2.3999632297*f32(i);
        let outgoing=n*sqrt(1.0-u)+sqrt(u)*(t*cos(phi)+b*sin(phi));
        if dot(outgoing,geo)>0.0 {
            incident+=trace_lit_path(base,point+geo*0.01,outgoing,diffuse_depth(base),i).xyz;
        }
    }
    return incident/f32(count);
}
fn indirect_diffuse_directional(base:u32,point:vec3<f32>,n:vec3<f32>,view:vec3<f32>,geo:vec3<f32>,color:vec3<f32>,metal:f32,ior:f32,count:u32)->vec3<f32>{
    let axis=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
    let t=unit(cross(axis,n));
    let b=cross(n,t);
    let phase=ao_phase(point);
    var incident=vec3<f32>(0.0);
    for(var i=0u;i<count;i++){
        var u=(f32(i)+0.5)/f32(count);
        if (u32(triangle_vector(base,57u).w)&2u)!=0u {u=diffuse_nested_u(point,i);}
        let phi=phase+2.3999632297*f32(i);
        let outgoing=n*sqrt(1.0-u)+sqrt(u)*(t*cos(phi)+b*sin(phi));
        if dot(outgoing,geo)>0.0 {
            let weight=directional_diffuse_weight(color,n,view,outgoing,metal,ior,true);
            if any(weight>vec3<f32>(0.0)){
                incident+=weight*trace_lit_path(base,point+geo*0.01,outgoing,diffuse_depth(base),i).xyz;
            }
        }
    }
    return incident/f32(count);
}
fn dielectric_fresnel(cos_i:f32,cos_t:f32,eta_i:f32,eta_t:f32)->f32 {
    let rs=(eta_i*cos_i-eta_t*cos_t)/max(eta_i*cos_i+eta_t*cos_t,1e-8);
    let rp=(eta_t*cos_i-eta_i*cos_t)/max(eta_t*cos_i+eta_i*cos_t,1e-8);
    return clamp((rs*rs+rp*rp)*0.5,0.0,1.0);
}
fn outside_radiance(base:u32,origin:vec3<f32>,direction:vec3<f32>,env:vec4<f32>)->vec3<f32> {
    let hit=scene_ray_radiance_origin(base,origin,direction);
    if hit.w>0.0 {return hit.xyz;}
    if env.x>0.0 {return environment_reflection(direction,direction,0.0,env.y);}
    return vec3<f32>(0.0);
}
// Smooth camera-ray transmission through one closed native dielectric.
// Refraction at both actual interfaces, exact dielectric Fresnel, bounded
// internal TIR. No screen-space fallback, nested media or light caustics.
fn ray_oct_decode(encoded:u32)->vec3<f32> {
    let v=unpack2x16snorm(encoded);
    var n=vec3<f32>(v,1.0-abs(v.x)-abs(v.y));
    if n.z<0.0 {n=vec3<f32>((vec2<f32>(1.0)-abs(n.yx))*select(vec2<f32>(-1.0),vec2<f32>(1.0),n.xy>=vec2<f32>(0.0)),n.z);}
    return unit(n);
}
fn scene_refracted(base:u32,point:vec3<f32>,view:vec3<f32>,normal:vec3<f32>,geo:vec3<f32>,ior:f32,shell:u32,env:vec4<f32>)->vec3<f32>{
    let incident=-view;
    var entry=select(normal,-normal,dot(normal,incident)>0.0);
    if dot(entry,geo)<=0.0 {entry=geo;}
    var inside=refract(incident,entry,1.0/ior);
    if length(inside)>1e-8 && dot(inside,geo)>=0.0 {entry=geo;inside=refract(incident,entry,1.0/ior);}
    var reflected=unit(reflect(incident,entry));
    if dot(reflected,geo)<=0.0 {reflected=unit(reflect(incident,geo));}
    let reflected_rgb=outside_radiance(base,point+geo*0.02,reflected,env);
    if length(inside)<1e-8 {return reflected_rgb;}
    inside=unit(inside);
    let enter_f=dielectric_fresnel(max(dot(-incident,entry),0.0),max(dot(-inside,entry),0.0),1.0,ior);
    var result=enter_f*reflected_rgb;
    var energy=1.0-enter_f;
    var origin=point-geo*0.02;
    for(var bounce=0u; bounce<3u; bounce+=1u){
        let exit=scene_ray_closest(origin,inside,shell);
        if exit.record==0u {break;}
        let q=origin+inside*exit.distance;
        let a=vector(exit.record,0u).xyz;let b=vector(exit.record,1u).xyz;let c=vector(exit.record,2u).xyz;
        let raw=unit(cross(b-a,c-a));
        // Interface normal faces incident medium regardless of winding.
        let exit_geo=select(raw,-raw,dot(raw,inside)>0.0);
        var medium_normal=raw;
        let normal_map=vector(exit.record,7u);
        if vector(exit.record,6u).w<0.0 || normal_map.w>0.0 {
            let e0=b-a;let e1=c-a;let delta=q-a;
            let d00=dot(e0,e0);let d01=dot(e0,e1);let d11=dot(e1,e1);
            let det=d00*d11-d01*d01;
            if abs(det)>1e-12 {
                let d20=dot(delta,e0);let d21=dot(delta,e1);
                let u=(d11*d20-d01*d21)/det;let v=(d00*d21-d01*d20)/det;
                if vector(exit.record,6u).w<0.0 {
                    medium_normal=unit(ray_oct_decode(data[exit.record+3u])*(1.0-u-v)+ray_oct_decode(data[exit.record+7u])*u+ray_oct_decode(data[exit.record+11u])*v);
                }
                // Dielectric records reuse the UV and texture slots for
                // numeric normal data. Evaluate actual exit barycentrics,
                // transformed UV tangent handedness, and the same atlas
                // coverage. Secondary footprint is mip0 in this tier.
                if normal_map.w>0.0 {
                    let first=vector(exit.record,5u);let last=vector(exit.record,6u);
                    let uv0=first.xy;let uv1=first.zw;let uv2=last.xy;
                    let uv=uv0*(1.0-u-v)+uv1*u+uv2*v;
                    let mapping=vector(exit.record,8u);
                    if covered(normal_map,uv,mapping) {
                        let duv0=(uv1-uv0)*mapping.xy;let duv1=(uv2-uv0)*mapping.xy;
                        let uv_det=duv0.x*duv1.y-duv1.x*duv0.y;
                        if abs(uv_det)>1e-12 {
                            let tangent_raw=(e0*duv1.y-e1*duv0.y)/uv_det;
                            let bitangent_raw=(e1*duv0.x-e0*duv1.x)/uv_det;
                            let tangent=tangent_raw-medium_normal*dot(medium_normal,tangent_raw);
                            let texel=sample_image(normal_map,uv,mapping,0.0);let value=select(vec3<f32>(0.0,0.0,1.0),texel.rgb*2.0-vec3<f32>(1.0),texel.a>1e-8);
                            if length(tangent)>1e-12 && length(bitangent_raw)>1e-12 && length(value)>1e-12 {
                                let t=unit(tangent);let sign=select(1.0,-1.0,dot(cross(medium_normal,t),bitangent_raw)<0.0);
                                medium_normal=unit(t*value.x+cross(medium_normal,t)*sign*value.y+medium_normal*value.z);
                            }
                        }
                    }
                }
            }
        }
        var exit_n=select(medium_normal,-medium_normal,dot(medium_normal,inside)>0.0);
        if dot(exit_n,exit_geo)<=0.0 {exit_n=exit_geo;}
        var leave=refract(inside,exit_n,ior);
        if length(leave)>1e-8 && dot(leave,exit_geo)>=0.0 {exit_n=exit_geo;leave=refract(inside,exit_n,ior);}
        if length(leave)>1e-8 {
            let direction=unit(leave);
            let f=dielectric_fresnel(max(dot(-inside,exit_n),0.0),max(dot(-direction,exit_n),0.0),ior,1.0);
            result+=energy*(1.0-f)*outside_radiance(base,q-exit_geo*0.02,direction,env);
            energy*=f;
        }
        // TIR retains all residual energy; partial exit Fresnel may also
        // produce a bounded internal reflected path.
        if energy<0.001 {break;}
        let reflected_inside=unit(reflect(inside,exit_n));
        inside=select(unit(reflect(inside,exit_geo)),reflected_inside,dot(reflected_inside,exit_geo)>0.0);
        origin=q+exit_geo*0.02;
    }
    return result;
}
// Isotropic GGX visible-normal sampling (Heitz). The BRDF/pdf ratio
// with separable Smith masking is F(VoH)*G1(NoL), so each individual ray
// carries bounded specular energy rather than post-blurring mirror pixels.
struct SpecularRay {direction:vec3<f32>, weight:vec3<f32>, valid:bool}
// Independently sampled front interface. Reuse the existing exact
// Fresnel split, same-object exit search and internal reflection budget.
fn rough_entry_normal(n:vec3<f32>,v:vec3<f32>,roughness:f32,u1:f32,u2:f32)->vec3<f32>{
    let helper=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
    let t=unit(cross(helper,n));let b=cross(n,t);
    let local=vec3<f32>(dot(v,t),dot(v,b),max(dot(v,n),1e-8));
    let alpha=max(roughness*roughness,1e-5);
    let vh=unit(vec3<f32>(alpha*local.xy,local.z));
    let lensq=dot(vh.xy,vh.xy);
    var t1=vec3<f32>(1.0,0.0,0.0);
    if lensq>1e-12 {t1=vec3<f32>(-vh.y,vh.x,0.0)/sqrt(lensq);}
    let t2=cross(vh,t1);
    let r=sqrt(u1);let phi=6.28318530718*u2;
    let a=r*cos(phi);var b2=r*sin(phi);
    let blend=0.5*(1.0+vh.z);
    b2=(1.0-blend)*sqrt(max(1.0-a*a,0.0))+blend*b2;
    let c=sqrt(max(1.0-a*a-b2*b2,0.0));
    let nh=a*t1+b2*t2+c*vh;
    let local_h=unit(vec3<f32>(alpha*nh.xy,max(nh.z,0.0)));
    let h=unit(local_h.x*t+local_h.y*b+local_h.z*n);
    return h;
}
fn rough_dielectric(base:u32,point:vec3<f32>,view:vec3<f32>,normal:vec3<f32>,geo:vec3<f32>,ior:f32,shell:u32,env:vec4<f32>,width:f32)->vec3<f32>{
    let count=max(1u,u32(triangle_vector(base,53u).w));
    let phase=ao_phase(point)/6.28318530718;
    var sum=vec3<f32>(0.0);
    for(var i=0u;i<count;i++){
        let facet=rough_entry_normal(normal,view,width,(f32(i)+0.5)/f32(count),fract(phase+f32(i)*0.61803398875));
        if dot(facet,geo)<=0.0 || dot(facet,view)<=0.0 {continue;}
        sum+=scene_refracted(base,point,view,facet,geo,ior,shell,env);
    }
    return sum/f32(count);
}
fn ggx_specular_ray(color:vec3<f32>,metal:f32,ior:f32,roughness:f32,n:vec3<f32>,v:vec3<f32>,u1:f32,u2:f32)->SpecularRay {
    let helper=select(vec3<f32>(0.0,0.0,1.0),vec3<f32>(0.0,1.0,0.0),abs(n.z)>0.9);
    let t=unit(cross(helper,n));let b=cross(n,t);
    let local=vec3<f32>(dot(v,t),dot(v,b),max(dot(v,n),1e-8));
    let alpha=max(roughness,0.08)*max(roughness,0.08);
    let vh=unit(vec3<f32>(alpha*local.xy,local.z));
    let lensq=dot(vh.xy,vh.xy);
    var t1=vec3<f32>(1.0,0.0,0.0);
    if lensq>1e-12 {t1=vec3<f32>(-vh.y,vh.x,0.0)/sqrt(lensq);}
    let t2=cross(vh,t1);
    let r=sqrt(u1);let phi=6.28318530718*u2;
    let a=r*cos(phi);var b2=r*sin(phi);
    let blend=0.5*(1.0+vh.z);
    b2=(1.0-blend)*sqrt(max(1.0-a*a,0.0))+blend*b2;
    let c=sqrt(max(1.0-a*a-b2*b2,0.0));
    let nh=a*t1+b2*t2+c*vh;
    let local_h=unit(vec3<f32>(alpha*nh.xy,max(nh.z,0.0)));
    let h=unit(local_h.x*t+local_h.y*b+local_h.z*n);
    let voh=max(dot(v,h),0.0);
    let l=unit(reflect(-v,h));
    let nl=dot(n,l);
    if nl<=0.0 {return SpecularRay(l,vec3<f32>(0.0),false);}
    let a2=alpha*alpha;
    let g1=2.0*nl/(nl+sqrt(a2+(1.0-a2)*nl*nl));
    return SpecularRay(l,fresnel(clamp(color,vec3<f32>(0.0),vec3<f32>(1.0)),metal,ior,voh)*g1,true);
}
fn ggx_scene_specular(base:u32,point:vec3<f32>,n:vec3<f32>,view:vec3<f32>,geometric:vec3<f32>,color:vec3<f32>,roughness:f32,metal:f32,ior:f32,env:vec4<f32>,count:u32)->vec4<f32> {
    var rgb=vec3<f32>(0.0);var any_hit=false;var moment2=0.0;
    let measure_variance=triangle_vector(base,70u).z>0.0;
    let phase=ao_phase(point)/6.28318530718;
    for(var i=0u;i<count;i+=1u){
        let u=(f32(i)+0.5)/f32(count);
        let v=fract(phase+f32(i)*0.61803398875);
        let ray=ggx_specular_ray(color,metal,ior,roughness,n,view,u,v);
        if !ray.valid || dot(ray.direction,geometric)<=0.0 {continue;}
        let hit=scene_ray_radiance(base,point,ray.direction,geometric);
        var radiance=hit.xyz;
        if hit.w>0.0 {any_hit=true;}else if env.x>0.0 {
            radiance=environment_reflection(ray.direction,ray.direction,0.0,env.y);
        }
        let value=ray.weight*radiance;
        rgb+=value/f32(count);
        if measure_variance {
            let luminance=dot(value,vec3<f32>(0.2126,0.7152,0.0722));
            moment2+=luminance*luminance/f32(count);
        }
    }
    let mean=dot(rgb,vec3<f32>(0.2126,0.7152,0.0722));
    let variance=select(0.0,max(0.0,moment2-mean*mean)/f32(count),measure_variance);
    return vec4<f32>(rgb,select(0.0,1.0+variance,any_hit));
}
fn world_vertex(base: u32, index: u32) -> vec3<f32> {
    var point = triangle_vector(base, 3u + index).xyz;
    let settings = triangle_vector(base, 68u);
    if triangle_vector(base,71u).x<=0.5 && settings.w > 0.5 {
        let height = sample_level(triangle_vector(base, 58u), triangle_vector(base, 15u + index).xy, triangle_vector(base, 19u)).a;
        point.z += (height - 0.5) * settings.z;
    }
    return point;
}
fn screen_vertex(base: u32, index: u32, point: vec3<f32>) -> vec3<f32> {
    let settings = triangle_vector(base, 68u);
    if triangle_vector(base,71u).x>0.5 || settings.w <= 0.5 { return triangle_vector(base, index).xyz; }
    let dimensions = triangle_vector(base, 67u);
    let delta = point - triangle_vector(base, 7u).xyz;
    let camera = vec3<f32>(
        dot(triangle_vector(base, 64u).xyz, delta),
        dot(triangle_vector(base, 65u).xyz, delta),
        dot(triangle_vector(base, 66u).xyz, delta));
    let reciprocal = 1.0 / max(dimensions.z - camera.z, 1e-6);
    let x = dimensions.x * 0.5 + camera.x * dimensions.z * reciprocal;
    let y = dimensions.y * 0.5 + camera.y * dimensions.z * reciprocal;
    return vec3<f32>((x - settings.x) * dimensions.w, (y - settings.y) * dimensions.w, reciprocal);
}
fn scene_packet_scalar(base:u32,index:u32)->f32 {
    let record=triangle_vector(base,64u+index/4u);
    return record[index%4u];
}
// Each plane is stored as (value-at-origin, dx, dy), with a high/low f32
// pair for each coefficient. Fused multiply-adds keep the local evaluation
// stable without doing per-pixel software binary64 arithmetic.
fn scene_plane_pair(base:u32,plane:u32,p:vec2<f32>)->vec2<f32> {
    let start=2u+plane*6u;
    let x=p.x-triangle_vector(base,64u).x;
    let y=p.y-triangle_vector(base,64u).y;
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
    if triangle_vector(base,71u).x>0.5 {
        return vec2<f32>(scene_plane_ratio(base,1u,p),scene_plane_ratio(base,2u,p));
    }
    return (a*s0.z*triangle_vector(base,15u).xy+b*s1.z*triangle_vector(base,16u).xy+c*s2.z*triangle_vector(base,17u).xy)/z;
}
fn oct_normal(n:vec3<f32>)->u32 {
    let q=n/max(abs(n.x)+abs(n.y)+abs(n.z),1e-8);
    var v=q.xy;
    if q.z<0.0 {v=(vec2<f32>(1.0)-abs(v.yx))*select(vec2<f32>(-1.0),vec2<f32>(1.0),v>=vec2<f32>(0.0));}
    return pack2x16snorm(clamp(v,vec2<f32>(-1.0),vec2<f32>(1.0)));
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= data[0] || id.y >= data[1] { return; }
    let tile = (id.y / 16u) * data[2] + id.x / 16u;
    let gpu_only=(data[4]&2048u)!=0u;
    var first=0u;var last=0u;
    if !gpu_only {first=data[8u+tile*2u];last=data[9u+tile*2u];}
    var gpu_bins=false;var complete_scan=false;
    if (data[4]&1024u)!=0u {
        let tile_meta=tile*3u;
        if resident_ordered_bins[tile_meta+2u]==0u {
            first=resident_ordered_bins[tile_meta];last=resident_ordered_bins[tile_meta+1u];gpu_bins=true;
        } else if gpu_only {
            // Exact CPU capacity preflight makes this unreachable on a
            // valid implementation. Do not emit an incomplete image if
            // it is nevertheless asserted: preserve source-order scanning.
            first=0u;last=data[data[3]];complete_scan=true;
        }
    }
    var accumulated = vec4<f32>(0.0);
    let samples=data[4]&255u;
    let denoise=(data[4]&256u)!=0u;
    let depth_preview=(data[4]&32768u)!=0u;
    var dof_sum=0.0;
    var dof_min=1e20;
    var dof_max=0.0;
    var dof_coverage=0.0;
    var accumulated_spec=vec4<f32>(0.0);
    var final_guide=vec4<u32>(0u);
    var guide_valid=true;
    for (var sample = 0u; sample < samples; sample++) {
    var offset = vec2<f32>(0.5);
    if samples == 4u { offset = vec2<f32>(0.25+0.5*f32(sample%2u),0.25+0.5*f32(sample/2u)); }
    if samples == 16u { offset=vec2<f32>(0.125+0.25*f32(sample%4u),0.125+0.25*f32(sample/4u)); }
    if samples == 64u { offset=vec2<f32>(0.0625+0.125*f32(sample%8u),0.0625+0.125*f32(sample/8u)); }
    let p = vec2<f32>(id.xy) + offset;
    var depth = -1.0;
    var receiver_depth = -1.0;
    var shadow_alpha = 0.0;
    var result = vec4<f32>(0.0);
    var winning_spec=vec4<f32>(0.0);
    var winning_guide=vec4<u32>(0u);
    for (var index = first; index < last; index++) {
        var record=0u;
        if gpu_bins {record=resident_ordered_bins[index];} else if complete_scan {record=index;} else {record=data[index];}
        let base = data[3] + 4u + record*112u;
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
        // All projected vertices are in front of the near plane. Reject
        // invalid/nonpositive interpolated depth before using it as a
        // perspective denominator (the comparison also rejects NaN).
        if !(legacy_z>0.0) || legacy_z>1e20 {continue;}
        var z=legacy_z;
        if triangle_vector(base,71u).x>0.5 {z=scene_plane_value(base,0u,p);}
        var rgba = triangle_vector(base,12u);
        if rgba.a <= 0.0 { continue; }
        // The zero-alpha result is still an opaque camera-depth winner.
        // Preserve front geometry, discard farther geometry irrespective of
        // layer order, and remove every secondary guide of a hidden winner.
        if triangle_vector(base,70u).y > 1.5 {
            if legacy_z > depth {
                depth=legacy_z;
                result=vec4<f32>(0.0);
                winning_spec=vec4<f32>(0.0);
                winning_guide=vec4<u32>(0u);
            }
            continue;
        }
        if triangle_vector(base,70u).y > 0.5 {
            if legacy_z <= receiver_depth { continue; }
            // World position uses legacy barycentric numerators, so it must
            // use the matching reciprocal-weight sum. The separately
            // compensated depth/UV plane can differ on huge clipped
            // triangles. Mixing them moves an exactly coplanar point
            // off the surface and causes false shadow/reflection hits.
            let point = (a*s0.z*w0+b*s1.z*w1+c*s2.z*w2)/legacy_z;
            var obscured = 0.0;
            let receiver=u32(triangle_vector(base,57u).z);
            for(var light_index=0u;light_index<u32(triangle_vector(base,23u).x);light_index+=1u) {
                if !receiver_has_light(receiver,light_index){continue;}
                let slot=24u+light_index*3u;
                if triangle_vector(base,slot+1u).w<=0.0 { continue; }
                let emitter=triangle_vector(base,slot);
                if emitter.w>2.5 {
                    obscured=max(obscured,area_obscured(light_index,emitter.xyz,triangle_vector(base,slot+2u),point));
                    continue;
                }
                var beam=1.0;
                if emitter.w>1.5 {beam=spot_beam(light_index,emitter.xyz-point);if beam<=0.0 {continue;}}
                let visibility=shadow_transport(point,emitter,triangle_vector(base,slot+2u));
                obscured=max(obscured,beam*(1.0-max(visibility.r,max(visibility.g,visibility.b))));
            }
            receiver_depth=legacy_z;
            shadow_alpha=rgba.a*obscured;
            continue;
        }
        if legacy_z <= depth { continue; }
        var candidate_spec=vec4<f32>(0.0);
        var candidate_guide=vec4<u32>(0u);
        var params = triangle_vector(base,9u);
        if params.w > 0.0 {
            let masked_emission=params.z<0.0;var emission_strength=0.0;var emission_mask=0.0;
            if masked_emission {emission_strength=-params.z;params.z=0.0;}
            // World position uses legacy barycentric numerators, so it must
            // use the matching reciprocal-weight sum. The separately
            // compensated depth/UV plane can differ on huge clipped
            // triangles. Mixing them moves an exactly coplanar point
            // off the surface and causes false shadow/reflection hits.
            let point = (a*s0.z*w0+b*s1.z*w1+c*s2.z*w2)/legacy_z;
            let view = unit(triangle_vector(base,7u).xyz-point);
            var n = unit((a*s0.z*triangle_vector(base,6u).xyz+b*s1.z*triangle_vector(base,13u).xyz+c*s2.z*triangle_vector(base,14u).xyz)/z);

            // The compositor admits two-sided triangles. Orient AO ray
            // origins to the visible geometric face, not a possibly reversed
            // authored/smoothed normal (which can point inside a closed mesh).
            let face_normal=unit(cross(w1-w0,w2-w0));
            let geometric_normal=select(face_normal,-face_normal,dot(face_normal,view)<0.0);
            var model=triangle_vector(base,20u);
            var occlusion=1.0;
            let tri=triangle_vector(base,18u).w>=256.0&&triangle_vector(base,18u).w<384.0;
            var tri_p=vec3<f32>(0.0);var tri_n=vec3<f32>(0.0,0.0,1.0);
            if tri {
                let l0=triangle_vector(base,15u);let l1=triangle_vector(base,16u);let l2=triangle_vector(base,17u);
                tri_p=(a*s0.z*l0.xyz+b*s1.z*l1.xyz+c*s2.z*l2.xyz)/legacy_z;
                tri_n=unit((a*s0.z*tri_normal(l0.w)+b*s1.z*tri_normal(l1.w)+c*s2.z*tri_normal(l2.w))/legacy_z);
            }
            let normal_map=triangle_vector(base,60u);
            if tri&&normal_map.w>0.0{
                n=tri_perturb(normal_map,triangle_vector(base,19u),tri_p,tri_n,n,triangle_vector(base,62u).xyz,triangle_vector(base,63u).xyz,triangle_vector(base,61u).yzw);
            }else if normal_map.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=triangle_vector(base,19u);var lod=0.0;let levels=triangle_vector(base,61u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*triangle_vector(base,15u).xy;let q1=s1.z*triangle_vector(base,16u).xy;let q2=s2.z*triangle_vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*normal_map.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*normal_map.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let texel=sample_image(normal_map,uv,mapping,lod);
                var value=texel.rgb*2.0-vec3<f32>(1.0);
                if texel.a<=1e-8||!covered(normal_map,uv,mapping) {value=vec3<f32>(0.0,0.0,1.0);}
                let tangent=triangle_vector(base,62u).xyz-n*dot(n,triangle_vector(base,62u).xyz);
                if length(tangent)>1e-12 && length(value)>1e-12 {
                    let t=unit(tangent);let sign=select(1.0,-1.0,dot(cross(n,t),triangle_vector(base,63u).xyz)<0.0);
                    n=unit(t*value.x+cross(n,t)*sign*value.y+n*value.z);
                }
            }
            let bump=triangle_vector(base,61u).yzw;
            if !tri&&bump.x!=0.0 {
                let maps=triangle_vector(base,58u);
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=triangle_vector(base,19u);var lod=0.0;let levels=triangle_vector(base,59u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*triangle_vector(base,15u).xy;let q1=s1.z*triangle_vector(base,16u).xy;let q2=s2.z*triangle_vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*maps.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*maps.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let uder=triangle_vector(base,62u);let vder=triangle_vector(base,63u);
                let realized=triangle_vector(base,69u);
                n=surface_bump_normal(n,geometric_normal,uder.xyz,vder.xyz,maps,uv,mapping,lod,bump,select(vec2<f32>(0.0),realized.xy,triangle_vector(base,63u).w== -2.0));
            }
            if tri&&triangle_vector(base,63u).w<0.0{
                let l0=triangle_vector(base,15u);let l1=triangle_vector(base,16u);let l2=triangle_vector(base,17u);
                let n0=tri_normal(l0.w);let n1=tri_normal(l1.w);let n2=tri_normal(l2.w);
                let raw=(a*s0.z*n0+b*s1.z*n1+c*s2.z*n2)/legacy_z;
                let settings=vec3<f32>(triangle_vector(base,59u).zw,triangle_vector(base,62u).w);
                n=tri_bump_metric(n,geometric_normal,w1-w0,w2-w0,tri_p,raw,l1.xyz-l0.xyz,l2.xyz-l0.xyz,n1-n0,n2-n0,triangle_vector(base,58u),triangle_vector(base,19u),settings,triangle_vector(base,69u).xyz);
            }
            let refraction_normal=n;
            if dot(n,view) < 0.0 { n = -n; }
            let maps=triangle_vector(base,58u);
            if tri&&maps.w>0.0 {
                let value=tri_sample(maps,triangle_vector(base,19u),tri_p,tri_n,true);
                params.x=value.r;model.z=value.g;occlusion=value.b;if masked_emission {emission_mask=value.a;}
            } else if maps.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=triangle_vector(base,19u);var lod=0.0;let levels=triangle_vector(base,59u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*triangle_vector(base,15u).xy;let q1=s1.z*triangle_vector(base,16u).xy;let q2=s2.z*triangle_vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*maps.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*maps.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                if covered(maps,uv,mapping) {
                    let value=sample_numeric_maps(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;if masked_emission {emission_mask=value.a;}
                }
            }
            var object_color=1.0;
            let field_marker=triangle_vector(base,18u).w;
            if field_marker<0.0 {
                let l0=triangle_vector(base,15u).xyz;let l1=triangle_vector(base,16u).xyz;let l2=triangle_vector(base,17u).xyz;
                let local=(a*s0.z*l0+b*s1.z*l1+c*s2.z*l2)/legacy_z;
                let f=triangle_vector(base,19u);
                let sample=object_field(local,f.x,u32(-field_marker-1.0));
                let centered=2.0*sample.x-1.0;
                object_color=1.0+centered*f.y;
                params.x=clamp(params.x+centered*f.z,0.0,1.0);
                n=object_field_normal(n,w1-w0,w2-w0,l1-l0,l2-l0,sample.yzw,f.w);
            }
            let ao=triangle_vector(base,23u);
            let cavity=triangle_vector(base,59u).y;
            if cavity>0.0 {
                occlusion=1.0-(cavity-1.0)*(1.0-occlusion);
                if ao.y>0.0 {occlusion=min(occlusion,ambient_visibility(point,geometric_normal,ao.y,u32(ao.z)));}
            } else if ao.y>0.0 {occlusion*=ambient_visibility(point,geometric_normal,ao.y,u32(ao.z));}
            let light = triangle_vector(base,10u);
            var direction = triangle_vector(base,11u);direction.w*=occlusion;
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
            var color = triangle_vector(base,8u).xyz*object_color;
            let texture=triangle_vector(base,18u);
            if tri {color*=tri_sample(texture,triangle_vector(base,19u),tri_p,tri_n,false).rgb;} else if texture.w>0.0 {
                let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
                let mapping=triangle_vector(base,19u);
                var lod=0.0;let levels=triangle_vector(base,20u).x;
                if levels>0.0 {
                    let dx=vec3<f32>(s1.y-s2.y,s2.y-s0.y,s0.y-s1.y)/area;
                    let dy=vec3<f32>(s2.x-s1.x,s0.x-s2.x,s1.x-s0.x)/area;
                    let reciprocal=vec3<f32>(s0.z,s1.z,s2.z);
                    let q0=s0.z*triangle_vector(base,15u).xy;let q1=s1.z*triangle_vector(base,16u).xy;let q2=s2.z*triangle_vector(base,17u).xy;
                    let du=(dx.x*q0+dx.y*q1+dx.z*q2-uv*dot(dx,reciprocal))/z*mapping.xy*texture.yz;
                    let dv=(dy.x*q0+dy.y*q1+dy.z*q2-uv*dot(dy,reciprocal))/z*mapping.xy*texture.yz;
                    lod=clamp(log2(max(1.0,max(length(du),length(dv)))),0.0,levels);
                }
                let sample=sample_image(texture,uv,mapping,lod);
                if transparent_border(texture.w) {
                    color*=mix(vec3<f32>(1.0),sample.rgb,sample.a);
                } else {color*=sample.rgb;rgba.a*=sample.a;}
            }
            let receiver=u32(triangle_vector(base,57u).z);
            let medium_id=u32(triangle_vector(base,48u).w);
            var scattered=vec3<f32>(0.0);
            if medium_id>=65536u {
                let paths=vec3<f32>(triangle_vector(base,49u).w,triangle_vector(base,50u).w,triangle_vector(base,51u).w);
                var weight=triangle_vector(base,52u).w*(1.0-model.z);
                var scatter_color=color;
                let optical=vec4<f32>(triangle_vector(base,59u).zw,triangle_vector(base,62u).w,triangle_vector(base,63u).w);
                if optical.w>0.0 {
                    var o=vec4<f32>(1.0);let mapping=triangle_vector(base,19u);
                    if tri{o=tri_sample(optical,mapping,tri_p,tri_n,true);}
                    else {let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);if covered(optical,uv,mapping){o=sample_numeric_maps(optical,uv,mapping,0.0);}}
                    weight*=o.a;scatter_color*=o.rgb;
                }
                if weight>0.0 {scattered=weight*single_scatter(base,point,view,medium_id,paths,scatter_color,receiver);}
                color*=1.0-weight;
            }
            var rgb = color*(direction.w+params.z)+light.xyz*light.w*(color*diffuse+vec3<f32>(spec));
            if model.y>0.0 {let f=fresnel(color,model.z,model.w,abs(dot(n,view)));rgb=color*params.z+(vec3<f32>(1.0)-f)*(1.0-model.z)*color*direction.w+light.xyz*light.w*brdf(color,n,view,l,params.x,model.z,model.w);}
            if masked_emission {rgb+=triangle_vector(base,69u).xyz*emission_strength*emission_mask;}
            let fill=triangle_vector(base,21u);
            if fill.w>0.0 {
                let fill_direction=unit(triangle_vector(base,22u).xyz);
                let fill_diffuse=max(dot(n,fill_direction),0.0);
                var fill_spec=0.0;
                if fill_diffuse>0.0 {
                    var power=1.0;
                    if exponent>0.0 {power=pow(max(dot(n,unit(view+fill_direction)),0.0),exponent);}
                    fill_spec=params.y*power;
                }
                if model.y>0.0 {rgb+=fill.xyz*fill.w*brdf(color,n,view,fill_direction,params.x,model.z,model.w);}else{rgb+=fill.xyz*fill.w*(color*fill_diffuse+vec3<f32>(fill_spec));}
            }
            for(var index=0u;index<u32(triangle_vector(base,23u).x);index+=1u) {
                if !receiver_has_light(receiver,index){continue;}
                let v=triangle_vector(base,24u+index*3u);let radiance=triangle_vector(base,25u+index*3u);let settings=triangle_vector(base,26u+index*3u);
                if v.w>2.5 {
                    rgb+=radiance.xyz*radiance.w*area_response(index,v.xyz,settings,point,color,n,view,vec4<f32>(params.x,model.z,model.w,params.y),model.y>0.0);
                    continue;
                }
                var delta=v.xyz;var limit=1e12;var attenuation=1.0;
                if v.w>0.0 {delta-=point;limit=length(delta);attenuation=settings.x*settings.x/max(dot(delta,delta),settings.x*settings.x*0.0001);}
                if v.w>1.5 {attenuation*=spot_beam(index,delta);if attenuation<=0.0 {continue;}}
                let direction=unit(delta);let diffuse=max(dot(n,direction),0.0);
                if diffuse<=0.0 {continue;}
                let transport=shadow_transport(point,v,settings);
                if max(transport.x,max(transport.y,transport.z))<=0.0 {continue;}
                var power=1.0;if exponent>0.0 {power=pow(max(dot(n,unit(view+direction)),0.0),exponent);}
                var response=color*diffuse+vec3<f32>(params.y*power);if model.y>0.0 {response=brdf(color,n,view,direction,params.x,model.z,model.w);}
                rgb+=radiance.xyz*radiance.w*attenuation*transport*response;
            }
            if medium_id>=65536u {rgb+=scattered;}
            let harmonics=array<f32,9>(0.2820947918,0.4886025119*n.y,0.4886025119*n.z,0.4886025119*n.x,1.0925484306*n.x*n.y,1.0925484306*n.y*n.z,0.3153915653*(3.0*n.z*n.z-1.0),1.0925484306*n.x*n.z,0.5462742153*(n.x*n.x-n.y*n.y));
            var irradiance=vec3<f32>(0.0);for(var i=0u;i<9u;i+=1u) {
                var c=triangle_vector(base,48u+i).xyz;if i==0u && receiver!=0u {c=receiver_sh0(base,receiver);}
                irradiance+=c*harmonics[i];
            }
            let f=fresnel(color,model.z,model.w,abs(dot(n,view)));
            if model.y>0.0 {rgb+=(vec3<f32>(1.0)-f)*(1.0-model.z)*color*max(irradiance,vec3<f32>(0.0))*occlusion;}else{rgb+=color*max(irradiance,vec3<f32>(0.0))*occlusion;}
            let bounce_count=u32(triangle_vector(base,55u).w);
            var gi_residual=vec3<f32>(0.0);
            if bounce_count>0u && triangle_vector(base,69u).w<1.0 {
                if (u32(triangle_vector(base,57u).w)&1u)!=0u && model.y>0.0 {
                    if any((1.0-model.z)*color>vec3<f32>(0.0)){
                        if triangle_vector(base,70u).z>1.5 {
                            let gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);gi_residual=gi;rgb+=gi;
                        }else{rgb+=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);}
                    }
                } else {
                    var diffuse_albedo=color;
                    if model.y>0.0 {diffuse_albedo*=(vec3<f32>(1.0)-f)*(1.0-model.z);}
                    if any(diffuse_albedo>vec3<f32>(0.0)){
                        if triangle_vector(base,70u).z>1.5 {
                            let gi=diffuse_albedo*indirect_diffuse(base,point,n,geometric_normal,bounce_count);gi_residual=gi;rgb+=gi;
                        }else{rgb+=diffuse_albedo*indirect_diffuse(base,point,n,geometric_normal,bounce_count);}
                    }
                }
            }
            let env=triangle_vector(base,57u);
            var hit_reflection=vec4<f32>(0.0);
            var rough_specular=vec4<f32>(0.0);
            let reflection_samples=u32(triangle_vector(base,23u).w);
            if reflection_samples>0u && triangle_vector(base,69u).w==0.0 {
                if model.y>0.0 && params.x>0.04 {
                    rough_specular=ggx_scene_specular(base,point,n,view,geometric_normal,color,params.x,model.z,model.w,env,reflection_samples);
                }else if (model.y>0.0 && params.x<=0.04) || (model.y<=0.0 && params.x<=0.15) {
                    hit_reflection=scene_ray_radiance(base,point,unit(reflect(-view,n)),geometric_normal);
                }
            }
            var rough_light=vec3<f32>(0.0);
            if rough_specular.w>0.0 {
                rgb+=rough_specular.xyz;
                rough_light=rough_specular.xyz;
            }else if hit_reflection.w>0.0 {
                if model.y>0.0 {rgb+=f*hit_reflection.xyz;}else{rgb+=params.y*hit_reflection.xyz;}
            }else if env.x>0.0 {let reflection=environment_reflection(n,view,params.x,env.y);if model.y>0.0 {rgb+=f*reflection;rough_light=f*reflection;}else{rgb+=params.y*reflection;}}
            // Screen refraction is a feature-gated sample of the resident
            // composited background entering this 3D group. Legacy documents
            // keep their established environment-only transmission response.
            let transmission=clamp(triangle_vector(base,69u).w,0.0,1.0);
            if transmission>0.0 && triangle_vector(base,71u).y>0.0 {
                let width=triangle_vector(base,54u).w;
                let shell=u32(triangle_vector(base,71u).y);
                var traced=vec3<f32>(0.0);
                if width>0.0 {
                    traced=rough_dielectric(base,point,view,n,geometric_normal,model.w,shell,env,width);
                }else{
                    traced=scene_refracted(base,point,view,n,geometric_normal,model.w,shell,env);
                }
                rgb=mix(rgb,traced,transmission);
            }else if transmission>0.0 && triangle_vector(base,71u).z==0.0 {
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
            if denoise && triangle_vector(base,70u).z>1.5 && bounce_count>0u && transmission==0.0 && rgba.a>=0.9999 {
                // Negative auxiliary w marks GI, never reused as specular variance.
                // Preserve even zero-hit samples so genuine energy can exchange.
                candidate_spec=vec4<f32>(gi_residual*rgba.a,-1.0);
                let instance=u32(triangle_vector(base,70u).w)&65535u;
                let rough=u32(round(clamp(params.x,0.0,1.0)*65535.0));
                candidate_guide=vec4<u32>(bitcast<u32>(legacy_z),oct_normal(geometric_normal),data[base],instance|(rough<<16u));
            } else if denoise && triangle_vector(base,70u).z>0.0 && triangle_vector(base,70u).z<1.5 && model.y>0.0 && params.x>=0.15 && reflection_samples>0u && transmission==0.0 && rgba.a>=0.9999 {
                candidate_spec=vec4<f32>(rough_light*rgba.a,max(rough_specular.w-1.0,0.0));
                let instance=u32(triangle_vector(base,70u).w)&65535u;
                let rough=u32(round(clamp(params.x,0.0,1.0)*65535.0));
                candidate_guide=vec4<u32>(bitcast<u32>(legacy_z),oct_normal(geometric_normal),data[base],instance|(rough<<16u));
            }
            rgba = vec4<f32>(rgb*rgba.a,rgba.a);

        }
        if triangle_vector(base,70u).x > 0.5 {
            let uv=perspective_uv(base,p,s0,s1,s2,a,b,c,z);
            let texture=triangle_vector(base,18u);
            let sample=sample_image(texture,uv,triangle_vector(base,19u),0.0);
            rgba=vec4<f32>(rgba.rgb*sample.rgb*sample.a,rgba.a*sample.a);
        }
        if rgba.a<=0.0 {continue;}
        // Only the actual native visibility winner may contribute topology.
        // Screen edge distance is barycentric times the opposite altitude.
        // Projected clip/fan edges are suppressed by the original-edge mask.
        let wire=data[base+2u];
        let mask=wire&7u;
        if mask!=0u {
            let width=f32(wire>>3u)/256.0;
            var dist=1e20;
            if (mask&1u)!=0u{dist=min(dist,abs(a*area)/max(length(s2.xy-s1.xy),1e-6));}
            if (mask&2u)!=0u{dist=min(dist,abs(b*area)/max(length(s0.xy-s2.xy),1e-6));}
            if (mask&4u)!=0u{dist=min(dist,abs(c*area)/max(length(s1.xy-s0.xy),1e-6));}
            let coverage=(1.0-smoothstep(max(0.0,width-0.5),width+0.5,dist))*min(width*2.0,1.0);
            if coverage>0.0{
                let luminance=dot(rgba.rgb/max(rgba.a,1e-6),vec3<f32>(0.2126,0.7152,0.0722));
                let ink=select(vec3<f32>(0.025,0.18,0.22),vec3<f32>(0.22,0.88,1.0),luminance<0.45);
                rgba=vec4<f32>(mix(rgba.rgb,ink*rgba.a,coverage),rgba.a);
                // Do not let reflection reconstruction wash over the UI ink.
                candidate_spec=vec4<f32>(0.0);candidate_guide=vec4<u32>(0u);
            }
        }
        depth = legacy_z;
        result = rgba;
        winning_spec=candidate_spec;
        winning_guide=candidate_guide;
    }
    if receiver_depth > depth && shadow_alpha > 0.0 {
        result = result*(1.0-shadow_alpha)+vec4<f32>(0.0,0.0,0.0,shadow_alpha);
        winning_guide=vec4<u32>(0u);
    }
    accumulated += result / f32(samples);
    // Actual depth winner, not a lighting-denoiser candidate; transparent
    // background contributes neither depth nor geometry coverage.
    if depth_preview && depth>0.0 && result.a>0.0 {
        dof_sum+=depth;dof_min=min(dof_min,depth);dof_max=max(dof_max,depth);dof_coverage+=1.0;
    }
    if denoise {
        if sample==0u {final_guide=winning_guide;}
        else {
            // Mixed coverage, material, instance or face-normal samples
            // remain raw. Do not filter antialiased silhouettes.
            let d0=bitcast<f32>(final_guide.x);
            let d1=bitcast<f32>(winning_guide.x);
            if winning_guide.y!=final_guide.y || winning_guide.z!=final_guide.z || winning_guide.w!=final_guide.w
                || abs(d0-d1)>max(abs(d0),1e-8)*0.01 {guide_valid=false;}
        }
        accumulated_spec+=winning_spec/f32(samples);
    }
    }
    let index=id.y*data[0]+id.x;
    output[index] = accumulated;
    if depth_preview {
        var guide=vec4<f32>(0.0);
        if dof_coverage>0.0 {guide=vec4<f32>(dof_sum/dof_coverage,dof_min,dof_max,dof_coverage/f32(samples));}
        // Reserve independent depth/coverage when lighting reconstruction is active.
        reflection_guides[index+select(0u,data[0]*data[1],denoise)]=bitcast<vec4<u32>>(guide);
    }
    if denoise {
        reflection_radiance[index]=accumulated_spec;
        reflection_guides[index]=select(vec4<u32>(0u),final_guide,guide_valid && accumulated.a>=0.9999);
    }
}
// Same object-local scalar and derivative as src/object_field.rs.
fn object_field_lattice(cell:vec3<i32>,seed:u32)->f32 {
    var h=seed^(bitcast<u32>(cell.x)*0x9e3779b9u)^(bitcast<u32>(cell.y)*0x85ebca6bu)^(bitcast<u32>(cell.z)*0xc2b2ae35u);
    h^=h>>16u;h*=0x7feb352du;h^=h>>15u;h*=0x846ca68bu;h^=h>>16u;
    return f32(h>>8u)*(1.0/16777215.0);
}
fn object_field(p:vec3<f32>,frequency:f32,seed:u32)->vec4<f32>{
    let q=p*frequency;let cell=vec3<i32>(floor(q));let f=q-vec3<f32>(cell);
    let sm=f*f*(vec3<f32>(3.0)-2.0*f);let der=6.0*f*(vec3<f32>(1.0)-f)*frequency;
    var value=0.0;var gradient=vec3<f32>(0.0);
    for(var mask=0u;mask<8u;mask+=1u){
        let high=vec3<bool>((mask&1u)!=0u,(mask&2u)!=0u,(mask&4u)!=0u);
        let h=object_field_lattice(cell+select(vec3<i32>(0),vec3<i32>(1),high),seed);
        let w=select(vec3<f32>(1.0)-sm,sm,high);
        let d=select(-der,der,high);
        value+=h*w.x*w.y*w.z;
        gradient+=h*vec3<f32>(d.x*w.y*w.z,w.x*d.y*w.z,w.x*w.y*d.z);
    }
    return vec4<f32>(value,gradient);
}
fn object_field_normal(n:vec3<f32>,a:vec3<f32>,b:vec3<f32>,la:vec3<f32>,lb:vec3<f32>,gradient:vec3<f32>,bump:f32)->vec3<f32>{
    let aa=dot(a,a);let ab=dot(a,b);let bb=dot(b,b);let det=aa*bb-ab*ab;
    if det<=1e-12 || bump==0.0 {return n;}
    let da=dot(la,gradient);let db=dot(lb,gradient);
    let g=(da*bb-db*ab)/det*a+(db*aa-da*ab)/det*b;
    let v=n-2.0*bump*(g-n*dot(g,n));
    return v/max(length(v),1e-12);
}
