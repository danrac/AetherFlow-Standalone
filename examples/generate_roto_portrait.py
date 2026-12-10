"""Generate a short pan from NASA's public-domain portrait (provenance in examples/roto). Not captured motion."""
from pathlib import Path
from PIL import Image
import json,subprocess
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/roto-portrait-plate';OUT.mkdir(exist_ok=True)
image=Image.open(ROOT/'examples/roto/astronaut.png').convert('RGBA')
for f in range(8):
 frame=image.transform((512,512),Image.Transform.AFFINE,(1,0,-f,0,1,0),Image.Resampling.BICUBIC)
 frame.save(OUT/f'frame-{f:06}.png')
(OUT/'manifest.json').write_text(json.dumps(dict(status='complete',firstFrame=0,lastFrame=7,completedFrames=8,fps=dict(num=24,den=1),width=512,height=512)))
(OUT/'Source.aetherflow.json').write_text((ROOT/'examples/editor-demo.json').read_text())
if not (OUT/'portrait.mov').exists():subprocess.run([str(ROOT/'target/release/afs-movie'),'encode',str(OUT),str(OUT/'portrait.mov'),'prores4444'],check=True)
print(OUT/'portrait.mov')
