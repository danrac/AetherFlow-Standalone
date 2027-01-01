// Actual native light geometry and controls, not substitutes. All area
// quadrature samples use the composition's authored transport count.
fn volume_light_scatter(x:vec3f,pos:vec3f,span:f32,ray:vec3f,d:vec3f,attenuation:f32,shadow:bool)->f32{
 if attenuation<=0.||length(d)<0.0001{return 0.;}
 if p[4].w>0.&&shadow&&nearest(pos,d,1.)<1.{return 0.;}
 let dir=d/length(d);var tau=0.;
 if p[3].y>0.{
  let ld=local(dir);
  let remaining=select(x,1.-x,ld>vec3f(0.))/max(abs(ld),vec3f(0.000001));
  let distance=min(length(d)/span,min(remaining.x,min(remaining.y,remaining.z)));
  let steps=u32(p[8].x);let step=distance/f32(steps);
  for(var k=0u;k<steps;k++){tau+=step*sample_at(x+ld*(f32(k)+0.5)*step).w;}
 }
 let g=p[8].z;let phase=(1.-g*g)/pow(max(0.001,1.+g*g-2.*g*dot(ray,dir)),1.5);
 return p[8].y*phase*attenuation*exp(-tau*p[3].x*p[3].y);
}
fn scatter(x:vec3f,pos:vec3f,span:f32,ray:vec3f)->vec3f{
 var light=vec3f(p[3].z);
 for(var j=0u;j<u32(p[15].x);j++){
  let k=16u+j*8u;let l=p[k];let color=p[k+1u];let emission=p[k+2u];let settings=p[k+3u];let kind=u32(emission.w);
  if kind==4u{light+=color.rgb*color.w;continue;} // isotropic ambient, no invented light direction
  let shadow=settings.z>0.5;
  if kind==3u{
   let u=p[k+4u];let v=p[k+5u];let side=u32(round(sqrt(u.w)));
   for(var i=0u;i<u32(u.w);i++){
    var uv=(vec2f(f32(i%side),f32(i/side))+vec2f(0.5))/f32(side)-vec2f(0.5);
    if v.w>0.5&&any(uv!=vec2f(0.)){
     var radius=0.;var angle=0.;if abs(uv.x)>abs(uv.y){radius=uv.x;angle=0.7853981633974483*uv.y/uv.x;}else{radius=uv.y;angle=1.5707963267948966-0.7853981633974483*uv.x/uv.y;}
     uv=radius*vec2f(cos(angle),sin(angle));
    }
    let d=l.xyz+u.xyz*uv.x+v.xyz*uv.y-pos;let dir=d/max(length(d),0.0001);
    var projected=max(dot(cross(u.xyz,v.xyz),dir),0.);if v.w>0.5{projected*=0.7853981633974483;}
    let weight=projected/(u.w*max(dot(d,d),1e-8));
    light+=color.rgb*color.w*volume_light_scatter(x,pos,span,ray,d,weight,shadow);
   }continue;
  }
  let d=select(l.xyz-pos,l.xyz*span*5.,kind==0u);
  var weight=select(1./(1.+dot(d,d)/max(0.001,l.w*l.w)),1.,kind==0u);
  if kind==2u{
   let direction=-d/max(length(d),0.0001);let c=dot(emission.xyz,direction);
   if c<settings.x{continue;}if c<settings.y{let t=(c-settings.x)/max(1e-6,settings.y-settings.x);weight*=t*t*(3.-2.*t);}
   let u=p[k+4u];let v=p[k+5u];let mask=u32(u.w);
   if mask>0u{
    if c<=0.{continue;}let a=dot(direction,u.xyz)/c;let b=dot(direction,v.xyz)/c;let coordinates=vec4f(-a,a,-b,b);
    let outer=p[k+6u];let inner=p[k+7u];
    for(var i=0u;i<4u;i++){
     if (mask&(1u<<i))==0u{continue;}let q=coordinates[i];
     if q>outer[i]{weight=0.;break;}if q<=inner[i]||inner[i]>=outer[i]{continue;}
     let t=(outer[i]-q)/(outer[i]-inner[i]);weight*=t*t*(3.-2.*t);
    }
   }
  }
  light+=color.rgb*color.w*volume_light_scatter(x,pos,span,ray,d,weight,shadow);
 }
 return light*p[4].xyz;
}
