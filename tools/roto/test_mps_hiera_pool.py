"""Focused MPS Hiera q-pool contiguous-input regression controls.

Run with the pinned Roto Python environment. No checkpoint or full inference
is needed; MPS cases are skipped unless --require-mps is supplied.
"""
from __future__ import annotations
import argparse
import importlib.util
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKER_PATH = ROOT / "native/roto/worker.py"
SPEC = importlib.util.spec_from_file_location("aetherflow_roto_worker", WORKER_PATH)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError("Cannot load the source Roto worker")
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)
import torch
from sam2.modeling.backbones.hieradet import Hiera


class MinimalHiera(Hiera):
    """A small structural fixture with the pinned Hiera-S q-pool schedule."""
    def __init__(self):
        torch.nn.Module.__init__(self)
        self.stage_ends = [0, 2, 13, 15]
        self.q_pool_blocks = [1, 3, 14]
        blocks = []
        for index in range(16):
            block = torch.nn.Module()
            if index in self.q_pool_blocks:
                pool = torch.nn.MaxPool2d((2, 2), stride=(2, 2))
                block.pool = pool
                block.attn = torch.nn.Module()
                block.attn.q_pool = pool
            blocks.append(block)
        self.blocks = torch.nn.ModuleList(blocks)


class Model(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.trunk = MinimalHiera()


class PoolAdapterTests(unittest.TestCase):
    def test_cpu_route_and_negative_non_square_cases_match_original(self):
        model = Model()
        pools = [model.trunk.blocks[i].pool for i in (1, 3, 14)]
        original = [pool.forward for pool in pools]
        report = WORKER._install_mps_hiera_pool_contiguous(model)
        self.assertEqual(report["newly_wrapped"], 3)
        for shape in ((2, 3, 5, 7), (1, 5, 3, 9)):
            count = 1
            for dim in shape:
                count *= dim
            value = (torch.arange(count, dtype=torch.float32).reshape(shape) - count / 2) / 17
            for pool, forward in zip(pools, original, strict=True):
                self.assertTrue(torch.equal(pool(value), forward(value)))
        self.assertEqual(WORKER._install_mps_hiera_pool_contiguous(model)["newly_wrapped"], 0)

    def test_invalid_late_pool_refuses_before_any_module_is_wrapped(self):
        model = Model()
        model.trunk.blocks[14].attn.q_pool = torch.nn.MaxPool2d((2, 2), stride=(2, 2))
        pools = [model.trunk.blocks[i].pool for i in (1, 3, 14)]
        forwards = [pool.forward for pool in pools]
        with self.assertRaises(ValueError):
            WORKER._install_mps_hiera_pool_contiguous(model)
        for pool, forward in zip(pools, forwards, strict=True):
            self.assertIs(pool.forward.__func__, forward.__func__)
            self.assertIs(pool.forward.__self__, forward.__self__)
            self.assertNotIn("_aetherflow_mps_contiguous_pool_original", pool.__dict__)

    def test_conflicting_plain_function_refuses_without_partial_install(self):
        model = Model()
        WORKER._install_mps_hiera_pool_contiguous(model)
        pools = [model.trunk.blocks[i].pool for i in (1, 3, 14)]
        pools[1].forward = lambda value: value
        before = [pool.forward for pool in pools]
        with self.assertRaises(RuntimeError):
            WORKER._install_mps_hiera_pool_contiguous(model)
        for pool, forward in zip(pools, before, strict=True):
            self.assertIs(pool.forward, forward)

    def require_mps(self):
        if not self.require_mps_flag:
            self.skipTest("MPS checks are opt-in; pass --require-mps on the supported host")
        if not torch.backends.mps.is_available():
            self.fail("MPS is required for this invocation but unavailable")
        WORKER._mps_budget_preflight(torch.mps)

    def test_mps_invalid_inputs_refuse_before_original_call(self):
        self.require_mps()
        model = Model()
        pool = model.trunk.blocks[1].pool
        original = pool.forward
        calls = []
        def tracked(module, value):
            calls.append(value)
            return original(value)
        from types import MethodType
        pool.forward = MethodType(tracked, pool)
        WORKER._install_mps_hiera_pool_contiguous(model)
        invalid = (
            torch.empty((0, 1, 2, 2), dtype=torch.float32, device="mps"),
            torch.empty((1, 1, 2), dtype=torch.float32, device="mps"),
            torch.empty((1, 1, 2, 2), dtype=torch.float16, device="mps"),
            torch.empty((), dtype=torch.float32, device="mps").expand((1, 12_582_913, 1, 1)),
        )
        for value in invalid:
            with self.assertRaises(ValueError):
                pool(value)
        self.assertEqual(calls, [])

    def test_mps_captured_stride_and_contiguous_controls_match_cpu(self):
        self.require_mps()
        model = Model()
        WORKER._install_mps_hiera_pool_contiguous(model)
        pool = model.trunk.blocks[1].pool
        original = pool.__dict__["_aetherflow_mps_contiguous_pool_original"]
        shape = (2, 192, 8, 8)
        strides = (36864, 1, 4608, 576)
        cpu = torch.arange(2 * 192 * 8 * 8, dtype=torch.float32).reshape(shape)
        unusual = torch.empty_strided(shape, strides, dtype=torch.float32, device="mps")
        unusual.copy_(cpu)
        expected = torch.nn.functional.max_pool2d(cpu, 2, 2)
        fixed = pool(unusual)
        control = original(unusual.contiguous())
        torch.mps.synchronize()
        self.assertEqual(tuple(unusual.stride()), strides)
        self.assertTrue(torch.equal(unusual.to("cpu"), cpu))
        self.assertTrue(torch.equal(fixed.to("cpu"), expected))
        self.assertTrue(torch.equal(fixed, control))

    def test_mps_shortcut_negative_non_square_cases_match_cpu(self):
        self.require_mps()
        model = Model()
        WORKER._install_mps_hiera_pool_contiguous(model)
        pool = model.trunk.blocks[1].pool
        for shape in ((1, 3, 5, 7), (2, 5, 3, 9)):
            count = 1
            for dim in shape:
                count *= dim
            cpu = (torch.arange(count, dtype=torch.float32).reshape(shape) - count / 2) / 17
            expected = torch.nn.functional.max_pool2d(cpu, 2, 2)
            actual = pool(cpu.to("mps"))
            torch.mps.synchronize()
            self.assertTrue(torch.equal(actual.to("cpu"), expected))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-mps", action="store_true")
    args, unittest_args = parser.parse_known_args()
    PoolAdapterTests.require_mps_flag = args.require_mps
    sys.argv = [sys.argv[0], *unittest_args]
    unittest.main()

if __name__ == "__main__":
    main()
