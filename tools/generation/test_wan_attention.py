"""Named CPU oracle and actual MPS parity for long-clip query chunking."""
import unittest
import os
os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "0"
import numpy as np
import torch
from wan_quality_worker import chunk_attention


def dispatch(q,k,v,**kwargs):
    return torch.nn.functional.scaled_dot_product_attention(q.transpose(1,2),k.transpose(1,2),v.transpose(1,2),**kwargs).transpose(1,2)


class WanAttention(unittest.TestCase):
    def test_mps_matches_independent_softmax_oracle_and_full_dispatch(self):
        if not torch.backends.mps.is_available():
            self.skipTest('Requires the real Metal device; not an inference test')
        rng = np.random.default_rng(497)
        arrays = [rng.normal(size=(1,n,12,128)).astype(np.float32) for n in [31,37,37]]
        q,k,v = arrays
        scores = np.einsum('bqhd,bkhd->bhqk', q,k)/np.sqrt(128.)
        scores -= scores.max(axis=-1,keepdims=True)
        weights = np.exp(scores);weights /= weights.sum(axis=-1,keepdims=True)
        expected = np.einsum('bhqk,bkhd->bqhd', weights,v)
        tensors = [torch.from_numpy(a).to('mps') for a in arrays]
        actual = chunk_attention(dispatch,*tensors,chunk_size=7,threshold=8,dropout_p=0.,is_causal=False)
        full = dispatch(*tensors,dropout_p=0.,is_causal=False)
        np.testing.assert_allclose(actual.cpu().numpy(),expected,atol=3e-6,rtol=2e-5)
        np.testing.assert_allclose(actual.cpu().numpy(),full.cpu().numpy(),atol=3e-6,rtol=2e-5)

    def test_bf16_mps_matches_rounded_input_oracle(self):
        if not torch.backends.mps.is_available():
            self.skipTest('Requires real Metal')
        rng = np.random.default_rng(912)
        tensors = [torch.from_numpy(rng.normal(size=(1,n,12,128)).astype(np.float32)).to('mps',dtype=torch.bfloat16) for n in [31,37,37]]
        q,k,v=[t.float().cpu().numpy() for t in tensors]
        scores=np.einsum('bqhd,bkhd->bhqk',q,k)/np.sqrt(128.)
        scores-=scores.max(axis=-1,keepdims=True)
        weights=np.exp(scores);weights/=weights.sum(axis=-1,keepdims=True)
        expected=np.einsum('bhqk,bkhd->bqhd',weights,v)
        actual=chunk_attention(dispatch,*tensors,chunk_size=7,threshold=8,dropout_p=0.,is_causal=False)
        np.testing.assert_allclose(actual.float().cpu().numpy(),expected,atol=.008,rtol=.01)

    def test_actual_wan_processor_parity_and_native_cold_warm_timing(self):
        if not torch.backends.mps.is_available():
            self.skipTest('Requires real Metal')
        import time
        import diffusers.models.transformers.transformer_wan as wan
        torch.manual_seed(37)
        layer=wan.WanAttention(dim=1536,heads=12,dim_head=128,processor=wan.WanAttnProcessor()).to(device='mps',dtype=torch.bfloat16).eval()
        hidden=torch.randn((1,96,1536),device='mps',dtype=torch.bfloat16)
        original=wan.dispatch_attention_fn
        calls=[]
        def bounded(q,k,v,**kwargs):
            calls.append((q.shape[1],k.shape[1]))
            return chunk_attention(original,q,k,v,chunk_size=17,threshold=32,**kwargs)
        with torch.inference_mode():
            expected=layer(hidden)
            wan.dispatch_attention_fn=bounded
            times=[]
            try:
                for _ in range(3):
                    torch.mps.synchronize();started=time.perf_counter()
                    actual=layer(hidden)
                    torch.mps.synchronize();times.append((time.perf_counter()-started)*1000)
            finally:
                wan.dispatch_attention_fn=original
            np.testing.assert_allclose(actual.float().cpu().numpy(),expected.float().cpu().numpy(),atol=.008,rtol=.015)
        self.assertEqual(calls,[(96,96)]*3)
        print('WAN processor GPU scope: one BF16 attention layer, 96 tokens; cold dispatch ms=%.3f, warm dispatch ms=%s; excludes model loading and video inference' % (times[0],times[1:]))

    def test_refuses_unsupported_chunked_inputs(self):
        q = torch.zeros(1,31,2,8);k=torch.zeros(1,37,2,8);v=k.clone()
        for kwargs in [dict(chunk_size=0),dict(is_causal=True),dict(dropout_p=.2),dict(attn_mask=torch.ones(31,37))]:
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                chunk_attention(dispatch,q,k,v,threshold=8,**kwargs)
        with self.assertRaises(ValueError):
            chunk_attention(dispatch,q,k,v[:,:,:,:4],threshold=8)


if __name__ == '__main__':
    unittest.main()
