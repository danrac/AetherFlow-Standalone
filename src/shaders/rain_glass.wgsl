// Scene-linear, premultiplied inputs. Only the final image is written.
@group(0) @binding(0) var<storage, read> p:array<vec4f>;
@group(0) @binding(1) var surface:texture_2d<f32>;
@group(0) @binding(2) var behind:texture_2d<f32>;
@group(0) @binding(3) var reflected:texture_2d<f32>;
@group(0) @binding(4) var maskTex:texture_2d<f32>;
@group(0) @binding(5) var dst:texture_storage_2d<rgba32float,write>;

@group(0) @binding(6) var<storage,read> water:array<vec4f>;
fn readAt(tex:texture_2d<f32>,uv:vec2f)->vec4f{
 let hi=vec2i(textureDimensions(tex))-vec2i(1);
 let a=clamp(uv,vec2f(0.),vec2f(hi));
 let q=vec2i(a);let b=min(q+vec2i(1),hi);let f=fract(a);
 return mix(mix(textureLoad(tex,q,0),textureLoad(tex,vec2i(b.x,q.y),0),f.x),
 mix(textureLoad(tex,vec2i(q.x,b.y),0),textureLoad(tex,b,0),f.x),f.y);
}
// Smooth union at actual overlaps only. The same gradient weights feed
// refraction and lighting. No persistent transfer of mass between beads.
fn joinCaps(a:vec4f,b:vec4f)->vec4f{
 let sharp=select(a,b,b.z>a.z);
 let k=p[7].x*min(0.85,min(a.z,b.z)*2.);
 if k<=0.0001{return sharp;}
 let t=clamp(0.5+0.5*(b.z-a.z)/k,0.,1.);
 let v=mix(a,b,t);
 return vec4f(v.xy,v.z+k*t*(1.-t),v.w);
}
// Reconstruct the height gradient from only the current tile's caps and
// swept wet segments. Uncoupled instances retain the original maximum.
// Elliptical contact patch with seeded lateral shear, a narrower uphill
// neck, and low-order ripples. Local coordinates follow the moving bead.
fn profile(v:vec2f,phase:f32,stretch:f32)->f32{
 let f=p[7].y;
 let a=sqrt(p[7].z*(1.+0.30*stretch+0.25*f*cos(phase)));
 let y=v.y/a;
 let x=v.x*a+f*(0.17*sin(phase+y*2.6)+0.12*y*cos(phase*3.));
 let u=x*(1.+f*(0.24*clamp(y,-1.,1.)+0.095*sin(phase*2.+y*3.65)));
 let w=y+f*(0.13*sin(phase*3.+x*3.4)+0.042*cos(phase+x*4.5));
 return 1.-u*u-w*w;
}
fn surfaceAt(pos:vec2f,origin:u32)->vec4f{
 let tile=vec2u(water[origin].xy);
 let coupling=p[8].x;
 var film=vec4f(0.);
 var trail=vec4f(0.);var drop=vec4f(0.);
 for(var i=0u;i<tile.y;i++){
   let q=water[tile.x+2u*i];
   let info=water[tile.x+2u*i+1u];
   let delta=q.zw-q.xy;
   if info.z>0. && (p[7].y>0. || p[7].z!=1.){
     let mid=pos-0.5*(q.xy+q.zw);
     let stretch=min(1.,length(delta)/info.x);
     if dot(mid,mid)>6.5*info.x*info.x{continue;}
     let axis=delta/max(0.00001,length(delta));
     let up=select(vec2f(sin(info.w),cos(info.w)),axis,stretch>0.0001);
     let basis=mat2x2f(vec2f(up.y,-up.x),up);
     let v=transpose(basis)*mid/info.x;
     let h=profile(v,info.w,stretch);
     if h<=0.{continue;}
     let dx=vec2f(0.012,0.);
     let g=vec2f(profile(v-dx,info.w,stretch)-profile(v+dx,info.w,stretch),
                 profile(v-dx.yx,info.w,stretch)-profile(v+dx.yx,info.w,stretch))/0.048;
     drop=joinCaps(drop,vec4f(basis*g,h,info.x));
     continue;
   }
   let t=clamp(dot(pos-q.xy,delta)/max(0.0001,dot(delta,delta)),0.,1.);
   let local=(pos-q.xy-t*delta)/info.x;
   // Integrate compact kernels along arc length so slow-moving drops
   // do not deposit more water solely because they have more samples.
   if info.z==0. && coupling>0. {
     let support=1.+coupling*0.68;
     let u=local/support;
     let k=max(0.,1.-dot(u,u));
     let arc=min(1.,length(delta)/(info.x*support));
     let mass=k*k*k*arc*info.y;
     film+=vec4f(u*mass, mass, mass*info.x);
   }
   let h=(1.-dot(local,local))*info.y;
   if h<=0.{continue;}
   if info.z>0.{
     drop=joinCaps(drop,vec4f(local,h,info.x));
   }else if h>trail.z{
     trail=vec4f(local*sqrt(info.y)*0.62,h,info.x);
   }
 }
 let legacy=joinCaps(drop,trail);
 if coupling<=0. || film.z<=0. {return legacy;}
 // One meniscus. Accumulate the sloping shoulders before lighting, with
 // a saturating pressure response and a smooth threshold at the dry edge.
 let amount=film.z;
 let level=max(0.,1.28*amount/(0.64+amount)-0.12);
 let slope=film.xy/max(amount,0.00001);
 let wet=vec4f(slope*0.94,level,film.w/max(amount,0.00001));
 let weight=drop.z*drop.z;
 let pooled=level*level;
 if pooled<=0. {return mix(legacy,drop,coupling);}
 let blend=weight/(pooled+weight);
 let combined=mix(wet,drop,blend);
 let height=min(1.18,sqrt(weight+pooled));
 return mix(legacy,vec4f(combined.xy,height,combined.w),coupling);

}
fn optics(pos:vec2f,bead:vec4f,subpixel:bool)->vec3f{
 let scale=p[6].z;
 let alpha=smoothstep(0.,min(1.,(1.15+p[4].z*scale)/max(0.01,bead.w)),bead.z);
 let n=bead.xy/(1.+p[4].z*scale/max(1.,bead.w));
 // Steepen the ray bend near curved shoulders. Bound grazing rays.
 let bend=1.+p[7].w*(0.52+0.99*sqrt(clamp(1.-bead.z,0.,1.)));
 let slope=n*inverseSqrt(1.+0.25*p[7].w*dot(n,n));
 let lens=pos-slope*(p[3].w*scale*alpha*bend);
 let blur=scale*mix(p[4].y,p[4].z,alpha);
 var sampleColor=readAt(behind,lens);
 if blur>0.1{
  let count=select(4,12,p[5].w>0. && !subpixel);
  for(var k=0;k<count;k++){
   let phase=f32(k)*2.399963;
   let disk=vec2f(cos(phase),sin(phase))*sqrt((f32(k)+0.5)/f32(count));
   sampleColor+=readAt(behind,lens+disk*blur);
  }
  sampleColor/=f32(count+1);
 }
 var color=sampleColor.rgb/max(sampleColor.a,0.00001);
 let normal=normalize(vec3f(n,sqrt(max(0.001,bead.z))));
 let fresnel=0.02+0.98*pow(1.-normal.z,5.);
 let glint=pow(max(0.,dot(normal,normalize(vec3f(-0.45,-0.67,0.58)))),24.);
 let reflection=readAt(reflected,pos+n*p[3].w*scale*2.);
 let wet=mix(color*p[5].rgb,reflection.rgb/max(0.00001,reflection.a),p[4].x*fresnel*reflection.a)+vec3f(glint*p[4].w);
 color=mix(color,wet,alpha);
 return color;
}
@compute @workgroup_size(8,8)
fn glass(@builtin(global_invocation_id) gid:vec3u){
 let dims=textureDimensions(dst); if any(gid.xy>=dims){return;}
 let xy=vec2i(gid.xy);let pos=vec2f(xy);let uv=(pos+0.5)/vec2f(dims);
 let src=textureLoad(surface,xy,0);
 if any(uv<p[0].xy*0.01)||any(uv>=p[0].zw*0.01)||src.a<=0.||p[6].y<=0.{textureStore(dst,xy,src);return;}
 let mask=select(1.,textureLoad(maskTex,xy,0).a,p[6].w>0.);
 if mask<=0.{textureStore(dst,xy,src);return;}
 let scale=p[6].z;
 let tileId=gid.x/24u+(gid.y/24u)*((dims.x+23u)/24u);
 // Stratified subpixel slope samples prevent bright edge sparkle. Keep
 // background sampling centered and retain the legacy neutral settings.
 if p[8].y>0. {
   let height=surfaceAt(pos,tileId).z;
   textureStore(dst,xy,vec4f(mix(src.rgb,vec3f(height*src.a),mask*p[6].y*p[1].z),src.a));
   return;
 }
 var color=vec3f(0.);
 if p[5].w>0. && water[tileId].y>0. && (p[7].y>0. || p[7].w>0. || p[7].z!=1.){
   let taps=array<vec2f,4>(vec2f(-0.375,-0.125),vec2f(0.125,-0.375),vec2f(0.375,0.125),vec2f(-0.125,0.375));
   var dry=0;
   for(var j=0;j<4;j++){
     let bead=surfaceAt(pos+taps[j],tileId);
     if bead.z>0.{color+=0.25*optics(pos,bead,true);}else{dry+=1;}
   }
   if dry>0{color+=0.25*f32(dry)*optics(pos,vec4f(0.),false);}
 }else{
   color=optics(pos,surfaceAt(pos,tileId),false);
 }
 let amount=clamp(mask*p[6].y*p[1].z,0.,1.);
 textureStore(dst,xy,vec4f(mix(src.rgb,color*src.a,amount),src.a));
}
