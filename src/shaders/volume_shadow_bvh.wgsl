fn nearest(eye:vec3f,ray:vec3f,limit:f32)->f32 {
 let count=u32(p[15].z);let tri_start=u32(p[15].w);let start=16u+8u*u32(p[15].x);
 let parallel=ray==vec3f(0.);let safe=select(ray,vec3f(1.),parallel);
 var hit=limit;var node=0u;
 while node<count{
  let base=start+node*3u;let lo=p[base].xyz;let hi=p[base+1u].xyz;
  let outside=vec3<bool>(eye.x<lo.x||eye.x>hi.x,eye.y<lo.y||eye.y>hi.y,eye.z<lo.z||eye.z>hi.z);
  if any(select(vec3<bool>(false),outside,parallel)){node=u32(p[base].w);continue;}
  let a=(lo-eye)/safe;let b=(hi-eye)/safe;
  let entry=select(min(a,b),vec3f(0.),parallel);let exit=select(max(a,b),vec3f(hit),parallel);
  if max(max(max(0.,entry.x),entry.y),entry.z)>min(min(min(hit,exit.x),exit.y),exit.z){node=u32(p[base].w);continue;}
  let first=u32(p[base+1u].w);let n=u32(p[base+2u].x);
  for(var i=0u;i<n;i++){
   let k=tri_start+3u*(first+i);
   // Exactly the original volume shadow/clip triangle arithmetic.
   let e=p[k+1u].xyz-p[k].xyz;let f=p[k+2u].xyz-p[k].xyz;
   let h=cross(ray,f);let det=dot(e,h);if abs(det)<0.00001{continue;}
   let s=eye-p[k].xyz;let u=dot(s,h)/det;let q=cross(s,e);let v=dot(ray,q)/det;let t=dot(f,q)/det;
   if u>=0.&&v>=0.&&u+v<=1.&&t>0.&&t<hit{hit=t;}
  }node+=1u;
 }
 return hit;
}
