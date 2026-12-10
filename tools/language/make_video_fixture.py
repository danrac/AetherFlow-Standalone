"""Development-only PyAV fixture encoding. These codec libraries are NOT shipped."""
from pathlib import Path
import av,numpy as np
from fractions import Fraction
root=Path(__file__).resolve().parents[2]/'out/prototype/language-fixture'
with av.open(str(root/'speech-delayed.mov'),'w') as out:
 video=out.add_stream('libx264',rate=24);video.width=320;video.height=180;video.pix_fmt='yuv420p'
 audio=out.add_stream('aac',rate=22050);audio.layout='mono'
 for i in range(144):
  frame=av.VideoFrame.from_ndarray(np.zeros((180,320,3),dtype=np.uint8),format='rgb24');frame.pts=i;frame.time_base=Fraction(1,24)
  for packet in video.encode(frame):out.mux(packet)
 for packet in video.encode():out.mux(packet)
 with av.open(str(root/'speech.aiff')) as source:
  cursor=22050 # Independently authored one-second source audio delay.
  for frame in source.decode(audio=0):
   frame.pts=cursor;frame.time_base=Fraction(1,22050);cursor+=frame.samples
   for packet in audio.encode(frame):out.mux(packet)
 for packet in audio.encode():out.mux(packet)
print(root/'speech-delayed.mov')
