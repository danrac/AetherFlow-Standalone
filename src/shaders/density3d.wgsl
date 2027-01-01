@group(0) @binding(0) var<storage,read> p:array<vec4f>;
@group(0) @binding(1) var field:texture_3d<f32>;
@group(0) @binding(2) var linear_filter:sampler;
@group(0) @binding(3) var next_field:texture_storage_3d<rgba16float,write>;
@group(0) @binding(4) var image:texture_storage_2d<rgba32float,write>;
fn sample_at(q:vec3f)->vec4f{
 if any(q<vec3f(0.))||any(q>vec3f(1.)){return vec4f(0.);}
 return textureSampleLevel(field,linear_filter,q,0.);
}
@group(0) @binding(5) var<uniform> simulation_time:f32;
@compute @workgroup_size(4,4,4)
fn advect(@builtin(global_invocation_id) gid:vec3u){
 let dx=1./f32(textureDimensions(field).x);
 let x=(vec3f(gid)+0.5)*dx;
 let q=x-sample_at(x).xyz/24.;
 let ex=vec3f(dx,0.,0.);
 let avg=(sample_at(q+ex)+sample_at(q-ex)+sample_at(q+ex.yxz)+sample_at(q-ex.yxz)+sample_at(q+ex.zyx)+sample_at(q-ex.zyx))/6.;
 let a=mix(sample_at(q),avg,p[0].w);
 // A pulsed jet and paired, traveling vortices produce rising lobes.
 // Velocity and density are advected together, in box lengths per second.
 let seed=p[0].x*0.097;
 let t=simulation_time*p[6].x;
 let phase=t*7.7+seed;
 let pulse=0.56*sin(phase+sin(phase*0.38))+0.3*sin(phase*1.73)+0.14*sin(phase*3.42);
 let width=p[1].z;
 let shift=p[6].z*width*vec2f(sin(t*4.2+seed)+0.48*sin(phase*1.73),cos(t*5.1+seed));
 let source=x-vec3f(0.5+shift.x,(p[10].w*0.01),0.5+shift.y);
 var radius=dot(source,source*vec3f(1.,1.8,1.));
 if p[10].z==1. {radius=pow(max(abs(source.x),max(abs(source.y),abs(source.z))),2.);}
 if p[10].z==2. {radius=dot(source,source*vec3f(0.35,12.,0.35));}
 let jet=exp(-radius/(width*width));
 let pressure=max(0.,1.+pulse*p[6].y);
 let inject=jet*p[1].y*pressure;
 let rho=min(3.,a.w*(1.-p[1].x)+inject)*smoothstep(0.,0.08,x.y);
 let h=(p[10].w*0.01)-x.y;
 let speed=p[7].x;
 let w=6.283185/p[7].y;
 let f=(x+vec3f(0.,t*0.36,0.))*w+seed;
 // Solenoidal sine modes. Each velocity component is independent of
 // its own coordinate. The second octave introduces smaller folds.
 let curl=sin(f.yzx+vec3f(1.3,-1.7,2.3)*t)+cos(f.zxy*0.74-vec3f(2.1,1.3,2.4)*t);
 let fine=sin(f.yzx*2.43+t*4.)*cos(f.zxy*2.1-t*3.);
 let center=x.xz-0.5-shift*exp(-max(0.,h)*6.);
 let r=length(center);
 let band=w*(h*0.82-speed*t*0.75)+seed;
 let envelope=exp(-dot(center,center)/(width*width*4.5));
 let radial=center/max(r,0.001)*sin(band)*envelope;
 let vortex=vec3f(radial.x,-cos(band)*envelope*(1.-r/width),radial.y);
 let force=vec3f(p[1].w,-2.1*p[0].y*min(1.,rho*4.),0.)+
    (curl*0.85+fine*p[7].z*1.6)*p[0].z+vortex*2.7*p[6].w;
 let flow=a.xyz*(1.-p[7].w)+force/24.;
 let inlet=vec3f(shift.x*1.8,-speed*(1.+pulse*p[6].y*0.65),shift.y*1.8);
 let v=clamp(mix(flow,inlet,min(1.,jet*2.4)),vec3f(-1.4),vec3f(1.4));
 textureStore(next_field,gid,vec4f(v,rho));
}
fn rot(v:vec2f,a:f32)->vec2f{return vec2f(v.x*cos(a)-v.y*sin(a),v.y*cos(a)+v.x*sin(a));}
fn local(v:vec3f)->vec3f{
 let a=vec3f(rot(v.xy,-radians(p[10].y)),v.z);
 let b=rot(a.zx,-radians(p[9].z));
 return vec3f(b.y,rot(vec2f(a.y,b.x),-radians(p[10].x)))/vec3f(p[9].x,1.,p[9].y);
}
fn world(v:vec3f)->vec3f{
 let x=rot(v.yz,-p[13].x);
 let y=rot(vec2f(x.y,v.x),-p[13].y);
 return vec3f(rot(vec2f(y.y,x.x),-p[13].z),y.x);
}
fn nearest(eye:vec3f,ray:vec3f,limit:f32)->f32 {
 var hit=limit;
 for(var i=0u;i<u32(p[15].y);i++){
  let k=16u+2u*u32(p[15].x)+3u*i;
  let e=p[k+1u].xyz-p[k].xyz; let f=p[k+2u].xyz-p[k].xyz;
  let h=cross(ray,f); let det=dot(e,h);
  if abs(det)<0.00001 {continue;}
  let s=eye-p[k].xyz;let u=dot(s,h)/det;let q=cross(s,e);
  let v=dot(ray,q)/det;let t=dot(f,q)/det;
  if u>=0. && v>=0. && u+v<=1. && t>0. && t<hit {hit=t;}
 }
 return hit;
}
fn scatter(x:vec3f,pos:vec3f,span:f32,ray:vec3f)->vec3f{
 var light=vec3f(p[3].z);
 for(var j=0u;j<u32(p[15].x);j++){
  let l=p[16u+j*2u];let color=p[17u+j*2u];
  let d=select(l.xyz*span*5.,l.xyz-pos,l.w>0.);
  if p[4].w>0. && nearest(pos,d,1.)<1.{continue;}
  let attenuation=select(1.,1./(1.+dot(d,d)/max(0.001,l.w*l.w)),l.w>0.);
  let dir=d/max(length(d),0.0001);
  // Midpoint optical-depth integration through the entire light segment.
  // Point lights inside the box stop at the light, not the opposite wall.
  var tau=0.;
  if p[3].y>0. {
   let ld=local(dir);
   let remaining=select(x,1.-x,ld>vec3f(0.))/max(abs(ld),vec3f(0.000001));
   let distance=min(length(d)/span,min(remaining.x,min(remaining.y,remaining.z)));
   let steps=u32(p[8].x);
   let step=distance/f32(steps);
   for(var k=0u;k<steps;k++){
    tau+=step*sample_at(x+ld*(f32(k)+0.5)*step).w;
   }
  }
  let g=p[8].z;
  let phase=(1.-g*g)/pow(max(0.001,1.+g*g-2.*g*dot(ray,dir)),1.5);
  light+=color.rgb*color.w*p[8].y*phase*attenuation*exp(-tau*p[3].x*p[3].y);
 }
 return light*p[4].xyz;
}
@compute @workgroup_size(8,8)
fn march(@builtin(global_invocation_id) gid:vec3u){
 let dims=textureDimensions(image);
 if any(gid.xy>=dims){return;}
 let screen=((vec2f(gid.xy)+0.5)/vec2f(dims)-0.5)*p[11].xy-p[11].zw;
 let view=normalize(world(vec3f(screen,-p[12].w)));
 let ray=local(view);
 let span=p[5].w*0.01*p[11].y;
 let center=vec3f(p[5].xy*0.01*p[11].xy,p[5].z);
 let origin=local(p[12].xyz-center)/span+0.5;
 let inv=1./select(ray,vec3f(0.000001),abs(ray)<vec3f(0.000001));
 let a=-origin*inv;let b=(1.-origin)*inv;
 let lo=min(a,b);let hi=max(a,b);
 var t=max(0.,max(lo.x,max(lo.y,lo.z)));
 var end=min(hi.x,min(hi.y,hi.z));
 if end<=t {return;}
 if p[14].z>0. {
  // The view ray is unit length in world space. Convert the nearest
  // opaque intersection back to the same units as the domain interval.
  end=nearest(p[12].xyz,view,end*span)/span;
 }
 let dt=max(1./(p[2].z*length(ray)),(end-t)/338.);
 var trans=1.;var rgb=vec3f(0.);
 t+=dt*0.5;
 for(var i=0;i<340;i++){
  if t>=end || trans<0.003 {break;}
  let x=origin+ray*t;
  let rho=sample_at(x).w;
  if rho<0.0004 {t+=dt*(1.+p[2].w);continue;}
  let alpha=1.-exp(-rho*p[3].x*dt);
  let time=p[14].y*p[6].x;
  let height=(p[10].w*0.01)-x.y;
  let f=x*34.+vec3f(0.,time*20.,0.);
  let tongues=sin(f.x+sin(f.y+time*3.))*cos(f.z+f.y*0.4);
  let flare=sin(time*13.5+p[0].x)+0.55*sin(time*23.7);
  let burn=0.36+0.085*p[8].w*(tongues+flare);
  let heat=smoothstep(0.02,0.95,rho)*(1.-smoothstep(0.06,burn,height))*(1.+p[8].w*(0.26*flare+0.23*tongues));
  let emission=p[3].w*vec3f(heat,heat*heat*0.34,0.038*heat*heat*heat);
  rgb+=trans*alpha*(scatter(x,p[12].xyz+view*t*span,span,view)*(1.-min(0.82,p[3].w*heat))+emission);
  trans*=1.-alpha;
  t+=dt;
 }
 var result=vec4f(rgb,1.-trans)*p[13].w;
 if p[14].x!=32. {
  let levels=select(65535.,255.,p[14].x==8.);
  let alpha=floor(result.a*levels+0.5)/levels;
  let straight=clamp(result.rgb/max(0.0000001,result.a),vec3f(0.),vec3f(1.));
  result=vec4f(floor(straight*levels+0.5)/levels*alpha,alpha);
 }
 textureStore(image,gid.xy,result);
}
