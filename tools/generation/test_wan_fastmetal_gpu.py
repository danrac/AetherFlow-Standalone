"""Independent small numerical oracles for the actual bundled MLX primitives.
CPU arithmetic here is a named validation reference, never production inference.
"""
import os,unittest
os.environ.update(FASTVIDEO_MLX_FAST_NORM='0',FASTVIDEO_MLX_DQ_GEMM='0',FASTVIDEO_CONFIGURE_LOGGING='0')
from wan_fastmetal_sample import bootstrap
bootstrap()
import numpy as np
import mlx.core as mx
from wan_fastmetal_core.fastwan import QuantizedMatrix,MLXQuantizationSpec,linear,layer_norm,rms_norm
from wan_fastmetal_core.sampling import MLXDMDSchedule,dmd_step
class MetalMath(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not mx.metal.is_available():raise unittest.SkipTest('Apple Metal unavailable')
        mx.set_default_device(mx.gpu)
    def test_affine_int8_projection_independent_unpack(self):
        rng=np.random.default_rng(71);rows,ins,outs=7,3072,128
        q=rng.integers(0,256,(outs,ins),dtype=np.uint32)
        packed=q[:,0::4]|(q[:,1::4]<<8)|(q[:,2::4]<<16)|(q[:,3::4]<<24)
        scales=rng.uniform(.0002,.002,(outs,ins//64)).astype(np.float16)
        biases=(-128*scales).astype(np.float16);x=rng.normal(0,.1,(rows,ins)).astype(np.float16)
        spec=MLXQuantizationSpec(mode='affine',bits=8,group_size=64)
        weight=QuantizedMatrix(mx.array(packed),mx.array(scales),mx.array(biases),spec,mx.float16)
        actual=np.array(linear(mx.array(x),weight)).astype(np.float32)
        unpacked=((packed[:,:,None]>>np.array([0,8,16,24],np.uint32))&255).reshape(outs,ins).astype(np.float32)
        dense=(unpacked*np.repeat(scales.astype(np.float32),64,axis=1)+np.repeat(biases.astype(np.float32),64,axis=1)).astype(np.float16).astype(np.float32)
        expected=x.astype(np.float32)@dense.T
        np.testing.assert_allclose(actual,expected,rtol=.008,atol=.003)
    def test_fp32_sensitive_norms(self):
        rng=np.random.default_rng(9);x=rng.normal(2,.2,(2,17,3072)).astype(np.float16);w=rng.uniform(.8,1.2,3072).astype(np.float16);xf=x.astype(np.float32)
        ref=(xf-xf.mean(-1,keepdims=True))/np.sqrt(xf.var(-1,keepdims=True)+1e-6)
        np.testing.assert_allclose(np.array(layer_norm(mx.array(x))),ref,atol=1e-5,rtol=1e-5)
        ref=((xf/np.sqrt((xf**2).mean(-1,keepdims=True)+1e-6)).astype(np.float16)*w).astype(np.float16)
        np.testing.assert_allclose(np.array(rms_norm(mx.array(x),mx.array(w))),ref,atol=.002,rtol=.002)
    def test_dense_attention_24_heads(self):
        rng=np.random.default_rng(8);q,k,v=[rng.normal(0,.2,(1,24,n,128)).astype(np.float16) for n in [17,19,19]]
        logits=(q.astype(np.float32)@k.astype(np.float32).swapaxes(-1,-2))/np.sqrt(128);weights=np.exp(logits-logits.max(-1,keepdims=True));weights/=weights.sum(-1,keepdims=True)
        ref=weights@v.astype(np.float32)
        actual=np.array(mx.fast.scaled_dot_product_attention(mx.array(q),mx.array(k),mx.array(v),scale=128**-.5))
        np.testing.assert_allclose(actual,ref,atol=.0003,rtol=.01)
    def test_prescribed_warped_dmd_update(self):
        from diffusers import FlowMatchEulerDiscreteScheduler
        scheduler=FlowMatchEulerDiscreteScheduler(shift=5.0);schedule=MLXDMDSchedule.from_torch_scheduler(scheduler)
        raw=np.array([1,.757,.522]);warped=5*raw/(1+4*raw);steps=[float(scheduler.timesteps[1000-i]) for i in [1000,757,522]]
        np.testing.assert_allclose(np.array(steps)/1000,warped,atol=1e-7)
        rng=np.random.default_rng(11);x,p,n=[rng.normal(size=(1,48,3,2,2)).astype(np.float32) for _ in range(3)]
        for i,t in enumerate(steps):
            nxt=steps[i+1] if i<2 else None
            actual=np.array(dmd_step(latents=mx.array(x),noise_input_latent=mx.array(x),pred_noise=mx.array(p),schedule=schedule,timestep=t,next_timestep=nxt,noise=mx.array(n) if nxt else None))
            clean=x-np.float32(warped[i])*p;expected=clean if nxt is None else (1-np.float32(warped[i+1]))*clean+np.float32(warped[i+1])*n
            np.testing.assert_allclose(actual,expected,atol=1e-6,rtol=1e-5)
    def test_image_conditioning_callsite_changes_only_first_frame_and_token_group(self):
        from wan_fastmetal_sample import conditioned_latents,conditioning_timesteps
        rng=np.random.default_rng(53);x=rng.normal(size=(1,48,3,30,52)).astype(np.float16);image=rng.normal(size=(1,48,1,30,52)).astype(np.float16)
        actual=np.array(conditioned_latents(mx.array(x),mx.array(image)));ref=x.copy();ref[:,:,0]=image[:,:,0]
        np.testing.assert_array_equal(actual,ref)
        np.testing.assert_array_equal(np.array(conditioned_latents(mx.array(x),None)),x)
        ts=np.array(conditioning_timesteps(1,1170,390,939.67236328125,True));expected=np.full((1,1170),939.67236328125,np.float32);expected[:,:390]=0
        np.testing.assert_array_equal(ts,expected)
        np.testing.assert_array_equal(np.array(conditioning_timesteps(1,1170,390,1000,False)),np.full((1,1170),1000,np.float32))
        with self.assertRaises(ValueError):conditioned_latents(mx.array(x),mx.zeros((1,48,2,30,52)))

if __name__=='__main__':unittest.main()
