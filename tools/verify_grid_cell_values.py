#!/usr/bin/env python3
"""CPU mathematical/reference + source parity witness, not GPU qualification."""
import pathlib,json,math,sys
p=pathlib.Path(__file__).resolve().parents[1]/'examples/plugins/external-builtin-grid'
old=pathlib.Path(sys.argv[1])/'examples/plugins/external-builtin-grid'
m=json.loads((p/'aetherflow-effect.json').read_text()); before=json.loads((old/'aetherflow-effect.json').read_text())
assert m['parameters'][:31]==before['parameters'] and len(m['parameters'])==34
assert [x['id'] for x in m['parameters'][31:]]==['cell_value_output','cell_min','cell_max']
s=(p/'grid.wgsl').read_text(); prior=(old/'grid.wgsl').read_text()
# Backward compatibility: remove exactly the new conditional branch/activation;
# remaining original line and legacy routines must be byte-identical.
a=s.index('        // Independent scalar fill.')
b=s.index('        var vertical=0.0;',a)
assert (s[:a]+s[b:]).replace(' || control(31u)>0.5;',';')==prior
MASK=0xffffffff
def grid_hash(x,y,seed):
 h=(x*0x9e3779b9 ^ y*0x85ebca6b ^ seed*0xc2b2ae35)&MASK
 h=((h^(h>>16))*0x7feb352d)&MASK
 h=((h^(h>>15))*0x846ca68b)&MASK
 h=h^(h>>16)
 return (h&0xffffff)/16777215
def cell_value(x,y,nx=8,ny=6,w=160,h=120,seed=17,a=.19,b=.77,inv=False,shift=(0,0)):
 ix=math.floor((x-shift[0])/(w/nx));iy=math.floor((y-shift[1])/(h/ny))
 random=grid_hash(ix%nx,iy%ny,seed+3907)
 v=1-random if inv else random
 lo,hi=sorted(max(0,min(1,v)) for v in (a,b))
 return lo+(hi-lo)*v
values=set()
for cx in range(-8,16):
 for cy in range(-6,12):
  points=[(cx*20+dx, cy*20+dy) for dx in (.5,5.5,10.5,19.5) for dy in (.5,5.5,10.5,19.5)]
  samples=[cell_value(x,y) for x,y in points]
  assert len(set(samples))==1
  v=samples[0]; assert .19<=v<=.77; values.add(v)
  for x,y in points:
   assert cell_value(x+160,y)==v==cell_value(x-160,y)==cell_value(x,y-120)==cell_value(x,y+120)
   assert cell_value(x,y,a=.77,b=.19)==v
   assert abs(cell_value(x,y,inv=True)+v-.96)<1e-12
   assert cell_value(x,y,a=.41,b=.41)==.41
assert len(values)>40
assert sum(abs(cell_value(x*20+.5,y*20+.5)-cell_value(x*20+.5,y*20+.5,seed=71))>.01 for x in range(8) for y in range(6))>40
# Periodic warp changes boundaries, not IDs/values. Negative coordinates wrap.
for ix in range(-181,200,7):
 for iy in range(-141,180,9):
  x,y=ix+0.5,iy+0.5
  shift=(3*math.sin(x*math.tau/160),2*math.sin(y*math.tau/120))
  # Floating-point arithmetic at an exact mathematical discontinuity
  # can round to either adjacent cell; interior coordinates must agree.
  phase=((x-shift[0])/20,(y-shift[1])/20)
  if all(abs(f-round(f))>1e-9 for f in phase):
   assert cell_value(x,y,shift=shift)==cell_value(x+160,y-120,shift=shift)
print(json.dumps(dict(result="PASS",kind="CPU reference and source parity",unique_cell_values=len(values),range=(.19,.77),constant_cells=True,periodic_negative_coords=True,seed_varies=True,invert_within_range=True,crossed_endpoints_sorted=True,legacy_manifest_31_records_exact=True,legacy_lines_shader_byte_exact=True)))
