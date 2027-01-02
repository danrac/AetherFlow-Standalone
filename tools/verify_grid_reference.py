#!/usr/bin/env python3
"""CPU mathematical witness for Grid 1.1. Native shader proof is separate."""
import hashlib,json,math, pathlib,sys
ROOT=pathlib.Path(__file__).resolve().parent.parent
P=ROOT/'examples/plugins/external-builtin-grid'
legacy=pathlib.Path(sys.argv[1])/'examples/plugins/external-builtin-grid'
a=json.loads((legacy/'aetherflow-effect.json').read_text());b=json.loads((P/'aetherflow-effect.json').read_text())
assert b['parameters'][:16]==a['parameters'] and len(b['parameters'])==34
s0=(legacy/'grid.wgsl').read_text();s1=(P/'grid.wgsl').read_text();suffix='    let phase=(local-anchor)/size;\n    let local_pixel='
assert s0[s0.index(suffix):]==s1[s1.index(suffix):]
assert s0[s0.index('fn blend_pattern'):s0.index('@compute')].strip()==s1[s1.index('fn blend_pattern'):s1.index('// Exact integer hash')].strip()
mask=0xffffffff
def h(x,y,seed):
 v=((x*0x9e3779b9)^(y*0x85ebca6b)^(seed*0xc2b2ae35))&mask
 v=((v^(v>>16))*0x7feb352d)&mask; v=((v^(v>>15))*0x846ca68b)&mask;v=v^(v>>16)
 return (v&0xffffff)/16777215

def mix(a,b,t):return a+(b-a)*t
def noise(x,y,n,seed):
 x=(x%1)*n;y=(y%1)*n;i,j=math.floor(x),math.floor(y);x-=i;y-=j;f=x*x*(3-2*x);g=y*y*(3-2*y)
 return mix(mix(h(i%n,j%n,seed),h((i+1)%n,j%n,seed),f),mix(h(i%n,(j+1)%n,seed),h((i+1)%n,(j+1)%n,seed),f),g)
def fractal(x,y,seed):
 return sum((2*noise(x,y,8*2**o,seed+137*o)-1)*(0.5**o) for o in range(3))/sum(0.5**o for o in range(3))
def stroke(phase,period,count,width,softness,offset,seed,alpha_rand,width_rand):
 if width<=0:return 0
 warped=phase-offset/period;center=math.floor(warped+.5);idx=center%count if count>0 else center
 opacity=1-alpha_rand*h(idx,0,seed+19); thick=width*(1+width_rand*(2*h(idx,1,seed+71)-1));nearest=abs(warped-center)*period
 return max(0,min(1,.5+(thick*.5-nearest)/softness))*opacity

def grid(x,y,seed=17,vertical=True,horizontal=True,warped=True,variation=True,invert=False):
 w,hg=160,120;nx,ny=7,9;sx,sy=w/nx,hg/ny
 warp_x=min(3,sx*.45)*fractal(x/w,y/hg,seed+211) if warped else 0
 warp_y=min(3,sy*.45)*fractal(x/w,y/hg,seed+997) if warped else 0
 ar,wr=(.62,.45) if variation else (0,0)
 vx=stroke(x/sx,sx,nx,2,1,warp_x,seed+123,ar,wr) if vertical else 0
 vy=stroke(y/sy,sy,ny,5,2,warp_y,seed+431,ar,wr) if horizontal else 0
 c=max(vx,vy);return 1-c if invert else c
pts=[(.5+x*3.1,.5+y*2.7) for x in range(-13,65) for y in range(-11,56)]
values=[grid(x,y) for x,y in pts];assert values==[grid(x,y) for x,y in pts];assert all(0<=v<=1 for v in values)
assert max(abs(a-grid(x+160,y)) for a,(x,y) in zip(values,pts))<1e-10
assert max(abs(a-grid(x,y+120)) for a,(x,y) in zip(values,pts))<1e-10
assert sum(abs(a-grid(x,y,seed=18))>.02 for a,(x,y) in zip(values,pts))>1000
assert sum(abs(a-grid(x,y,warped=False))>.02 for a,(x,y) in zip(values,pts))>1000
assert all(grid(x,y,vertical=False,horizontal=False)==0 and grid(x,y,vertical=False,horizontal=False,invert=True)==1 for x,y in pts)
for x,y in pts:
 assert grid(x,y,vertical=True,horizontal=False,warped=False)==grid(x,y+17.5,vertical=True,horizontal=False,warped=False)
 assert grid(x,y,vertical=False,horizontal=True,warped=False)==grid(x+17.5,y,vertical=False,horizontal=True,warped=False)
 assert abs(grid(x,y)+grid(x,y,invert=True)-1)<1e-12
assert sum(grid(x,0.0,horizontal=False,warped=False,variation=False)>0.5 for x in range(160))<sum(grid(0.0,y,vertical=False,warped=False,variation=False)>0.5 for y in range(120))
# Two touching equal-sized slabs: local UV 0..1 mapped through exactly 2x3
# integer physical repeats. The surface seam at world x=1 joins the
# same periodic lattice despite differing local object origins.
for j in range(101):
 y=j/100*120*3
 assert abs(grid(160*2,y)-grid(0,y))<1e-10
 assert abs(grid(160*2-0.00001,y)-grid(-0.00001,y))<1e-10
print(json.dumps({'result':'PASS','kind':'CPU-reference-only','sample_count':len(pts),'axes_disabled_invert':True,'axis_separation_and_width':True,'touching_slab_uv_repeat_mathematical_seam':True,'periodic_x_y':True,'seed_deterministic':True,'seed_variation_and_fractal_distortion':True,'legacy_manifest_first_16_values_exact':True,'legacy_original_blend_and_kernel_suffix_byte_exact':True,'new_shader_sha256':hashlib.sha256((P/'grid.wgsl').read_bytes()).hexdigest()}))
