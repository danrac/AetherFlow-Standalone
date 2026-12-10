"""GPU-only MFLUX image conversion with a scoped ImageUtil override."""
from __future__ import annotations

from contextlib import contextmanager
from typing import Iterator


def _require_gpu(mx) -> None:
    try:
        available = mx.is_available(mx.gpu)
    except Exception as error:
        raise RuntimeError("MLX Metal GPU is unavailable") from error
    if not available:
        raise RuntimeError("MLX Metal GPU is unavailable")


def to_pil(mx, decoded_latents, image_util_class=None):
    """Convert MFLUX decoder output to PIL, keeping pixel math on MLX Metal."""
    _require_gpu(mx)
    if image_util_class is None:
        from mflux.utils.image_util import ImageUtil as image_util_class

    shape = tuple(decoded_latents.shape)
    if len(shape) == 5 and shape[2] != 1:
        raise ValueError("5D decoder output must have singleton axis 2")
    if len(shape) not in (4, 5):
        raise ValueError("decoder output must be 4D NCHW or 5D with singleton axis 2")

    if (shape[0] < 1 or shape[1] not in (3, 4)
            or any(dimension < 1 for dimension in shape[2:])):
        raise ValueError("decoder output must contain non-empty RGB or RGBA images")

    with mx.stream(mx.gpu):
        if len(shape) == 5:
            images = mx.squeeze(decoded_latents, axis=2, stream=mx.gpu)
        else:
            images = decoded_latents

        # Check input validity on device before clipping can conceal infinities.
        finite = mx.all(mx.isfinite(images, stream=mx.gpu), stream=mx.gpu)
        mx.eval(finite)
        if not bool(finite.item()):
            raise ValueError("decoder output contains non-finite values")

        # MFLUX's own helper preserves its dtype-sensitive denormalization behavior.
        images = image_util_class._denormalize(images)
        images = mx.transpose(images, (0, 2, 3, 1), stream=mx.gpu)
        images = mx.array.astype(images, mx.float32, stream=mx.gpu)
        images = mx.round(images * 255.0, stream=mx.gpu)
        images = mx.array.astype(images, mx.uint8, stream=mx.gpu)
        mx.eval(images)

    # Device-to-host transfer is only for handing final bytes to Pillow's codec.
    import numpy as np
    from PIL import Image

    pixels = np.array(images)
    if pixels.dtype != np.uint8 or pixels.ndim != 4:
        raise RuntimeError("MLX image quantization returned an invalid byte buffer")
    return Image.fromarray(pixels[0])


@contextmanager
def image_util_gpu_output(mx, image_util_class=None) -> Iterator[None]:
    """Temporarily replace only ``ImageUtil.to_pil`` for one generation scope."""
    _require_gpu(mx)
    if image_util_class is None:
        from mflux.utils.image_util import ImageUtil as image_util_class

    original_descriptor = image_util_class.__dict__.get("to_pil")
    if original_descriptor is None:
        raise TypeError("ImageUtil must define to_pil directly")

    def gpu_to_pil(decoded_latents):
        return to_pil(mx, decoded_latents, image_util_class)

    image_util_class.to_pil = staticmethod(gpu_to_pil)
    try:
        yield
    finally:
        image_util_class.to_pil = original_descriptor
