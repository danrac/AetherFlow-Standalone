// Twelve groups of motion/appearance controls, material, canvas, camera,
// rotation/amount, live birth window, then light and triangle records.
@group(0) @binding(0) var<storage,read> p:array<vec4f>;
@group(0) @binding(3) var input_image:texture_2d<f32>;
struct Vertex {
 @builtin(position) pos:vec4f,
 @location(0) uv:vec2f,
 @location(1) tint:vec4f,
 @location(2) detail:vec2f,
}
fn rand(i:u32)->f32 {
 var x=i*747796405u+2891336453u;
 x=((x>>((x>>28u)+4u))^x)*277803737u;
 return f32((x>>22u)^x)/4294967296.;
}
fn rnd(i:u32)->vec3f {return vec3f(rand(i),rand(i+1u),rand(i+2u))*2.-1.;}
fn rot(v:vec2f,a:f32)->vec2f {return vec2f(v.x*cos(a)-v.y*sin(a),v.y*cos(a)+v.x*sin(a));}
fn view(v:vec3f)->vec3f {
 let z=rot(v.xy,p[15].z);
 let y=rot(vec2f(v.z,z.x),p[15].y);
 return vec3f(y.y,rot(vec2f(z.y,y.x),p[15].x));
}
fn blocked(eye:vec3f,ray:vec3f)->bool {
 for(var i=0u;i<u32(p[17].y);i++){
  let k=18u+2u*u32(p[17].x)+3u*i;
  let e=p[k+1u].xyz-p[k].xyz; let f=p[k+2u].xyz-p[k].xyz;
  let h=cross(ray,f); let det=dot(e,h);
  if abs(det)<0.00001 {continue;}
  let s=eye-p[k].xyz;let u=dot(s,h)/det;let q=cross(s,e);
  let v=dot(ray,q)/det;let t=dot(f,q)/det;
  if u>=0. && v>=0. && u+v<=1. && t>0. && t<1. {return true;}
 }
 return false;
}
fn lighting(center:vec3f)->vec3f{
 if p[12].x==0. {return vec3f(1.);}
 if p[12].x==2. {return vec3f(p[12].z);}
 var light=vec3f(p[12].y);
 for(var j=0u;j<u32(p[17].x);j++){
  let l=p[18u+j*2u];let color=p[19u+j*2u];
  let d=select(l.xyz,l.xyz-center,l.w>0.);
  let attenuation=select(1.,1./(1.+dot(d,d)/max(0.001,l.w*l.w)),l.w>0.);
  light+=color.rgb*color.w*attenuation*(0.35+0.65*max(0.,view(d).z/max(length(d),0.001)));
 }
 return light*p[12].z;
}
struct Motion {position:vec4f,velocity:vec4f}
fn simulate(ii:u32)->Motion {
 let burst=f32(ii)>=p[16].z;
 let birth=select(bitcast<u32>(p[16].w)+ii,0x80000000u+ii-u32(p[16].z),burst);
 let id=birth*31u+u32(p[0].x)*100003u;
 let age=max(0.,select(p[16].y-f32(ii)/max(p[0].y,0.0001),p[16].x,burst));
 let t=clamp(age/p[0].z,0.,1.);
 let size=p[13].xy;
 var offset=rnd(id);
 if p[1].w==0. {offset=vec3f(0.);}
 if p[1].w==2. {
  let az=rand(id)*6.283185; let r=sqrt(max(0.,1.-offset.y*offset.y));
  offset=vec3f(r*cos(az),offset.y,r*sin(az))*pow(rand(id+2u),0.333333);
 }
 if p[1].w==3. {offset.y=0.;}
 let spawn=vec3f(p[2].xy*size*0.01,p[2].z)+offset*vec3f(p[3].xy*size*0.005,p[3].z*0.5);
 let vel=p[4].xyz+rnd(id+3u)*p[2].w;
 let g=vec3f(0.,p[4].w,0.);
 let drag=p[3].w;
 let damp=exp(-drag*age);
 var path=vel*age+0.5*g*age*age;
 if drag*age>0.001 {
  let dt=(1.-damp)/drag;
  path=vel*dt+g*((age-dt)/drag);
 }
 let phase=rnd(id+6u)*3.14159;
 let wave=phase+age*p[5].y*vec3f(6.28,4.4,5.3);
 let center=spawn+path+(sin(wave)-sin(phase))*p[5].x;
 let velocity=vel*damp+g*select(age,(1.-damp)/max(0.00001,drag),drag>0.00001);
 return Motion(vec4f(center,age),vec4f(velocity,bitcast<f32>(id)));
}
@group(0) @binding(4) var<storage,read_write> baked:array<Motion>;
@compute @workgroup_size(64)
fn bake(@builtin(global_invocation_id) idx:vec3u){
 if idx.x<arrayLength(&baked){baked[idx.x]=simulate(idx.x);}
}
@vertex fn vs_main(@builtin(vertex_index) vi:u32,@builtin(instance_index) ii:u32)->Vertex {
 let corners=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),vec2f(-1,1),vec2f(1,-1),vec2f(1,1));
 let uv=corners[vi];
 var out:Vertex;
 out.pos=vec4f(2.,2.,0.,1.);
 let size=p[13].xy;
 var state:Motion;
 if p[17].z>0. {
  let k=u32(p[17].z)+ii*2u;
  state=Motion(p[k],p[k+1u]);
 } else {state=simulate(ii);}
 let center=state.position.xyz;
 let age=state.position.w;
 let t=clamp(age/p[0].z,0.,1.);
 let id=bitcast<u32>(state.velocity.w);
 let phase=rnd(id+6u)*3.14159;
 let eye=p[14].xyz;
 let cam=view(center-eye);
 let z=-cam.z;
 if z<p[11].x || z>p[11].y || blocked(eye,center-eye){return out;}
 let radius=mix(p[6].x,p[6].y,t)*(1.+p[6].z*(rand(id+9u)*2.-1.));
 let angle=radians(p[5].w+p[5].z*age);
 let xy=rot(uv*radius*vec2f(1.,p[6].w),angle);
 let tilt=radians(p[10].x+p[10].y*age);
 let card=vec3f(xy.x,xy.y*cos(tilt),xy.y*sin(tilt));
 let trail=view(state.velocity.xyz)*uv.y*p[10].z*0.0005;
 let vertex=cam+select(card,view(card),p[11].w>0.)+trail;
 let depth=max(0.01,-vertex.z);
 let ndc=(vertex.xy*p[14].w/depth+p[13].zw)*vec2f(2.,-2.)/size;
 out.pos=vec4f(ndc*depth,0.,depth);
 out.uv=uv;
 let fade=smoothstep(0.,max(0.00001,p[9].x),t+0.00001)*smoothstep(0.,max(0.00001,p[9].y),1.-t);
 let pulse=1.-p[11].z*(0.5+0.5*sin(age*10.+phase.x));
 let tint=mix(p[7],p[8],t);
 out.tint=vec4f(tint.rgb*lighting(center),tint.a*fade*pulse*p[15].w);
 out.detail=vec2f(phase.x,age);
 return out;
}
@fragment fn fs_main(in:Vertex)->@location(0) vec4f {
 let uv=in.uv;
 let r=length(uv);
 let edge=1.-smoothstep(1.-max(p[9].z,min(1.,fwidth(r))),1.,r);
 var a=edge;
 if p[9].w==1. {a=edge*exp(-4.*r*r);}
 if p[9].w==2. {a=edge*min(1.,exp(-14.*r*r)+exp(-24.*min(abs(uv.x),abs(uv.y))));}
 if p[9].w==3. {
  let dims=vec2i(textureDimensions(input_image));
  let pixel=clamp(vec2i((uv*0.5+0.5)*vec2f(dims)),vec2i(0),dims-1);
  let tex=textureLoad(input_image,pixel,0);
  return tex*vec4f(in.tint.rgb,1.)*in.tint.a;
 }
 if p[9].w==4. {
  let q=uv*6.+in.detail.x;
  let d=sin(q.x+sin(q.y*1.6))+cos(q.y*1.3+sin(q.x*2.+in.detail.y));
  a=edge*exp(-2.*r*r)*(0.68+0.16*d);
 }
 let shade=mix(1.,clamp(0.55+dot(uv,vec2f(-0.32,-0.48)),0.,1.),p[10].w);
 return vec4f(in.tint.rgb*shade,1.)*(a*in.tint.a);
}
