"""Native MPS retry-extent oracle; CPU work is fixture/oracle and stroke geometry."""
from pathlib import Path
import importlib.util,os,unittest
os.environ['PYTORCH_ENABLE_MPS_FALLBACK']='0'
import numpy as np
import torch
ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location('retry_worker',ROOT/'native/roto/worker.py')
w=importlib.util.module_from_spec(spec);spec.loader.exec_module(w)

class RetryGpuTests(unittest.TestCase):
 def setUp(self):
  if not torch.backends.mps.is_available():raise RuntimeError('Native MPS is required; this is not a CPU fallback test')
  self.strokes=[{'mode':'foreground','points':[[8.,8.],[20.,16.]],'radius':2.},{'mode':'background','points':[[1.,1.],[30.,1.]],'radius':2.}]
 def test_gpu_extents_match_independent_sparse_mask_oracle(self):
  for bounds in [(0,0,0,0),(3,4,22,18),(0,0,31,23)]:
   x0,y0,x1,y1=bounds;mask=np.zeros((24,32),dtype=bool)
   # Sparse extremal pixels, not a solid rectangle: holes must not shrink the extent.
   for x,y in [(x0,y0),(x1,y0),(x0,y1),(x1,y1)]:mask[y,x]=True
   points,labels,box=w.gpu_retry_prompt(torch.from_numpy(mask).to('mps'),self.strokes,32,24)
   mx=max(4.,(x1-x0)*.05);my=max(4.,(y1-y0)*.05)
   expected=np.array([max(0,x0-mx),max(0,y0-my),min(32,x1+1+mx),min(24,y1+1+my)],dtype=np.float32)
   np.testing.assert_array_equal(box,expected)
   self.assertEqual(set(labels.tolist()),{0,1});self.assertLessEqual(len(points),6)
   self.assertTrue(np.isfinite(points).all());self.assertTrue((points[:,0]>=0).all());self.assertTrue((points[:,0]<32).all())
 def test_empty_wrong_device_dtype_and_fallback_are_refused(self):
  with self.assertRaisesRegex(ValueError,'bounded MPS'):w.gpu_retry_prompt(torch.zeros((24,32),dtype=torch.bool),self.strokes,32,24)
  with self.assertRaisesRegex(ValueError,'bounded MPS'):w.gpu_retry_prompt(torch.zeros((24,32),device='mps'),self.strokes,32,24)
  with self.assertRaisesRegex(ValueError,'no selected extent'):w.gpu_retry_prompt(torch.zeros((24,32),device='mps',dtype=torch.bool),self.strokes,32,24)
  os.environ['PYTORCH_ENABLE_MPS_FALLBACK']='1'
  try:
   with self.assertRaisesRegex(ValueError,'fallback disabled'):w.gpu_retry_prompt(torch.ones((24,32),device='mps',dtype=torch.bool),self.strokes,32,24)
  finally:os.environ['PYTORCH_ENABLE_MPS_FALLBACK']='0'

if __name__=='__main__':unittest.main()
