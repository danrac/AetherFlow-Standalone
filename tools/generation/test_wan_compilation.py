"""Named NumPy math oracle for the compiled default WAN MPS route, not a full-model oracle."""
import os
from pathlib import Path
os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',TORCHINDUCTOR_USE_FAST_MATH='0',TORCHINDUCTOR_COMPILE_THREADS='1',TORCHINDUCTOR_CACHE_DIR=str(Path(__file__).resolve().parents[2]/'out/gpu/wan-compile-cache'))
import unittest
import numpy as np
import torch
from test_wan_attention import dispatch


class WanCompilation(unittest.TestCase):
    def setUp(self):
        if not torch.backends.mps.is_available():
            self.skipTest('Requires real Metal, with CPU fallback disabled')
        self.assertEqual(torch.__version__.split('+')[0],'2.15.0')

    def test_compiled_attention_matches_independent_rounded_input_oracle(self):
        rng=np.random.default_rng(1357)
        tensors=[torch.from_numpy(rng.normal(size=(1,n,12,128)).astype(np.float32)).to('mps',dtype=torch.bfloat16) for n in [31,37,37]]
        q,k,v=[x.float().cpu().numpy() for x in tensors]
        score=np.einsum('bqhd,bkhd->bhqk',q,k)/np.sqrt(128.)
        score-=score.max(axis=-1,keepdims=True)
        prob=np.exp(score);prob/=prob.sum(axis=-1,keepdims=True)
        expected=np.einsum('bhqk,bkhd->bqhd',prob,v)
        compiled=torch.compile(dispatch,fullgraph=True,dynamic=False)
        with torch.inference_mode():actual=compiled(*tensors,dropout_p=0.,is_causal=False)
        np.testing.assert_allclose(actual.float().cpu().numpy(),expected,atol=.008,rtol=.01)

    def test_compiled_fp32_normalization_modulation_and_bf16_boundary(self):
        rng=np.random.default_rng(2468)
        x=torch.from_numpy(rng.normal(size=(1,96,1536)).astype(np.float32)).to('mps',dtype=torch.bfloat16)
        other=[torch.from_numpy(rng.normal(size=(1536,)).astype(np.float32)).to('mps') for _ in range(4)]
        weight,bias,scale,shift=other
        def production_math(x,weight,bias,scale,shift):
            normalized=torch.nn.functional.layer_norm(x.float(),(1536,),weight,bias,1e-6)
            return (normalized*(1+scale)+shift).to(x.dtype)
        a=x.float().cpu().numpy();w,b,s,t=[v.cpu().numpy() for v in other]
        centered=a-a.mean(axis=-1,keepdims=True)
        normalized=centered/np.sqrt((centered*centered).mean(axis=-1,keepdims=True)+1e-6)
        expected=(normalized*w+b)*(1+s)+t
        # Named CPU rounding oracle only; all production pixel math stays on MPS.
        expected=torch.from_numpy(expected).to(torch.bfloat16).float().numpy()
        compiled=torch.compile(production_math,fullgraph=True,dynamic=False)
        with torch.inference_mode():actual=compiled(x,weight,bias,scale,shift)
        np.testing.assert_allclose(actual.float().cpu().numpy(),expected,atol=.03125,rtol=.008)


if __name__=='__main__':unittest.main()
