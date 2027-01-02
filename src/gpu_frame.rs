//! Device-resident linear RGBA32F frame shared by GPU render stages.
//!
//! CPU `Image` values are admitted at explicit upload boundaries. GPU stages
//! can transfer ownership of an RGBA32F texture into a frame and pass it to
//! later stages without mapping pixels back to the CPU.

use crate::{
    document::Time,
    error,
    gpu_context::{self, GpuContext, LogicalTextureLease},
    render::{Image, ImageRole},
    Result,
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;
static CPU_IMAGE_UPLOAD_CALLS: AtomicU64 = AtomicU64::new(0);

/// Number of CPU `Image` frames admitted through the GPU upload boundary.
/// This is diagnostic evidence for production-path tests, not a performance
/// counter for individual pixels.
pub fn cpu_image_upload_calls() -> u64 {
    CPU_IMAGE_UPLOAD_CALLS.load(Ordering::Relaxed)
}

pub fn reset_cpu_image_upload_calls() {
    CPU_IMAGE_UPLOAD_CALLS.store(0, Ordering::Relaxed);
}

#[derive(Clone)]
pub struct GpuFrame {
    context: Arc<GpuContext>,
    texture: Arc<wgpu::Texture>,
    _logical_texture: Arc<LogicalTextureLease>,
    // Optional retained-cache ownership moves with every consumer clone.
    _retained_reservation: Option<Arc<gpu_context::TransientReservation>>,
    width: u32,
    height: u32,
    time: Time,
    role: ImageRole,
    depth: u8,
    hdr: bool,
}

impl GpuFrame {
    /// Wrap a GPU-produced RGBA32Float texture for downstream GPU stages.
    ///
    /// The caller must create `texture` on `context.device` with the frame
    /// dimensions and `TEXTURE_BINDING | STORAGE_BINDING | COPY_SRC |
    /// COPY_DST` usage. This constructor validates metadata and size; wgpu
    /// validates texture ownership and bindings when a stage uses it.
    #[expect(
        clippy::too_many_arguments,
        reason = "Public GPU frame constructor preserves independently validated metadata for existing callers"
    )]
    pub fn from_texture(
        context: Arc<GpuContext>,
        texture: Arc<wgpu::Texture>,
        width: u32,
        height: u32,
        time: Time,
        role: ImageRole,
        depth: u8,
        hdr: bool,
    ) -> Result<Self> {
        validate_dimensions(&context, width, height)?;
        if !matches!(depth, 8 | 16 | 32) {
            return Err(error(
                "INVALID_VALUE",
                "gpu-frame.depth",
                "working precision must be 8, 16, or 32 bpc",
            ));
        }
        time.validated()?;
        if texture.size().width != width
            || texture.size().height != height
            || texture.format() != wgpu::TextureFormat::Rgba32Float
            || texture.mip_level_count() != 1
        {
            return Err(error(
                "INVALID_VALUE",
                "gpu-frame.texture",
                "frame texture must be a single-mip RGBA32Float image matching frame dimensions",
            ));
        }
        let logical_texture = Arc::new(context.track_logical_texture(&texture)?);
        Ok(Self {
            context,
            texture,
            _logical_texture: logical_texture,
            _retained_reservation: None,
            width,
            height,
            time,
            role,
            depth,
            hdr,
        })
    }

    /// Retain the same resident pixels while assigning the time metadata for
    /// a static source's current timeline request.
    pub fn with_time(&self, time: Time) -> Result<Self> {
        time.validated()?;
        Ok(Self {
            context: self.context.clone(),
            texture: self.texture.clone(),
            _logical_texture: self._logical_texture.clone(),
            _retained_reservation: self._retained_reservation.clone(),
            width: self.width,
            height: self.height,
            time,
            role: self.role,
            depth: self.depth,
            hdr: self.hdr,
        })
    }

    pub(crate) fn with_retained_reservation(mut self,reservation:gpu_context::TransientReservation)->Self {
        self._retained_reservation=Some(Arc::new(reservation));self
    }

    /// Upload an existing CPU frame into a shared RGBA32Float GPU texture.
    pub fn upload_image(image: &Image, depth: u8, hdr: bool) -> Result<Self> {
        CPU_IMAGE_UPLOAD_CALLS.fetch_add(1, Ordering::Relaxed);
        let context =
            gpu_context::shared().map_err(|e| error("GPU_UNAVAILABLE", "gpu-frame", &e))?;
        validate_dimensions(&context, image.width, image.height)?;
        let expected = (image.width as usize)
            .checked_mul(image.height as usize)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-frame", "pixel count overflow"))?;
        if image.pixels.len() != expected
            || image
                .pixels
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
        {
            return Err(error(
                "INVALID_IMAGE",
                "gpu-frame",
                "frame pixels are missing or nonfinite",
            ));
        }
        let texture = create_frame_texture(&context, image.width, image.height, "GPU frame");
        let bytes: Vec<u8> = image
            .pixels
            .iter()
            .flatten()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 16),
                rows_per_image: Some(image.height),
            },
            wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
        );
        Self::from_texture(
            context,
            Arc::new(texture),
            image.width,
            image.height,
            image.time,
            image.role,
            depth,
            hdr,
        )
    }

    /// Read the resident frame at an explicit CPU boundary.
    pub fn readback_image(&self) -> Result<Image> {
        self.context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-frame", &message))?;
        let row_bytes = self
            .width
            .checked_mul(16)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-frame", "row size overflow"))?;
        let stride = row_bytes
            .checked_add(255)
            .map(|n| n & !255)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-frame", "row stride overflow"))?;
        let size = (stride as u64)
            .checked_mul(self.height as u64)
            .filter(|size| *size <= MAX_FRAME_BYTES)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-frame", "readback exceeds limit"))?;
        let buffer = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU frame boundary readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("GPU frame boundary readback"),
                });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self.context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|e| error("GPU_READBACK_ERROR", "gpu-frame", &e.to_string()))?;
        receiver
            .recv_timeout(Duration::from_secs(2))
            .map_err(|e| error("GPU_READBACK_ERROR", "gpu-frame", &e.to_string()))?
            .map_err(|e| error("GPU_READBACK_ERROR", "gpu-frame", &e.to_string()))?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| error("GPU_READBACK_ERROR", "gpu-frame", &e.to_string()))?;
        let mut pixels = Vec::with_capacity(self.width as usize * self.height as usize);
        for y in 0..self.height as usize {
            let start = y * stride as usize;
            let row = &mapped[start..start + row_bytes as usize];
            for pixel in row.chunks_exact(16) {
                pixels.push(std::array::from_fn(|channel| {
                    let offset = channel * 4;
                    f32::from_le_bytes(pixel[offset..offset + 4].try_into().unwrap())
                }));
            }
        }
        drop(mapped);
        buffer.unmap();
        if pixels.iter().flatten().any(|value| !value.is_finite()) {
            return Err(error(
                "INVALID_IMAGE",
                "gpu-frame",
                "GPU frame contains nonfinite output",
            ));
        }
        self.context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-frame", &message))?;
        Ok(Image {
            role: self.role,
            width: self.width,
            height: self.height,
            time: self.time,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub(crate) fn resident_bytes(&self) -> u64 {
        self.width as u64 * self.height as u64 * 16
    }

    pub fn time(&self) -> Time {
        self.time
    }

    pub fn role(&self) -> ImageRole {
        self.role
    }

    pub fn depth(&self) -> u8 {
        self.depth
    }

    pub fn hdr(&self) -> bool {
        self.hdr
    }

    /// Wait for all work submitted to the shared queue before this marker.
    /// This is a synchronization boundary for resident-frame benchmarks and
    /// interop; it does not map or copy frame pixels to the CPU.
    pub fn wait_for_gpu_completion(&self) -> Result<()> {
        self.context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-frame", &message))?;
        let submission = self.context.queue.submit(std::iter::empty());
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|failure| error("GPU_WAIT_ERROR", "gpu-frame", &failure.to_string()))?;
        self.context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-frame", &message))?;
        Ok(())
    }

    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub(crate) fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub(crate) fn texture_arc(&self) -> Arc<wgpu::Texture> {
        self.texture.clone()
    }
}

fn validate_dimensions(context: &GpuContext, width: u32, height: u32) -> Result<()> {
    let device_limits = context.device.limits();
    let bytes = (width as u64)
        .checked_mul(height as u64)
        .and_then(|size| size.checked_mul(16))
        .filter(|size| *size <= MAX_FRAME_BYTES)
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-frame", "frame exceeds memory limit"))?;
    if bytes == 0
        || width > device_limits.max_texture_dimension_2d
        || height > device_limits.max_texture_dimension_2d
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-frame",
            "frame dimensions exceed GPU limits",
        ));
    }
    Ok(())
}

pub(crate) fn create_frame_texture(
    context: &GpuContext,
    width: u32,
    height: u32,
    label: &str,
) -> wgpu::Texture {
    context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}
