//! Exact direct-window box blur for small packed-mask radii.
//!
//! The prefix-based implementation remains the fallback for larger radii.
//! This path seeds each four-byte output group from clipped u8 source samples,
//! then slides the integer sum across adjacent centers without materializing
//! prefix pages.

use super::{GpuMaskPages, PrefixAxis};
use crate::{error, gpu_context::GpuContext, Result};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const DIRECT_BOX_WGSL: &str = include_str!("shaders/vector_mask_box_direct.wgsl");
pub(crate) const MAX_DIRECT_BOX_RADIUS: u32 = 16;

static DIRECT_BOX_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "GPU_VECTOR_ERROR",
        "gpu-mask-pages.direct-box",
        &message.to_string(),
    )
}

fn cancelled_error() -> crate::Error {
    error("RENDER_SUPERSEDED", "gpu-mask-pages", "render canceled")
}

fn request_is_bounded(width: u32, height: u32, page_rows: u32, radius: u32) -> bool {
    width > 0
        && height > 0
        && width.is_multiple_of(4)
        && height.is_multiple_of(4)
        && page_rows > 0
        && radius > 0
        && radius <= MAX_DIRECT_BOX_RADIUS
        && radius < page_rows
}

fn prefers_direct_box(axis: PrefixAxis, radius: u32, width: u32, height: u32) -> bool {
    if radius == 0 || radius > MAX_DIRECT_BOX_RADIUS {
        return false;
    }
    if axis == PrefixAxis::Vertical || radius <= 4 {
        return true;
    }
    u64::from(width) * u64::from(height) <= 1_920 * 1_080 && radius <= 12
}

fn pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    super::compute_pipeline(
        context,
        &DIRECT_BOX_PIPELINE,
        DIRECT_BOX_WGSL,
        "Paged direct packed-u8 mask box blur",
    )
}

impl GpuMaskPages {
    pub(crate) fn prefers_direct_box(&self, axis: PrefixAxis, radius: u32) -> bool {
        prefers_direct_box(axis, radius, self.layout.width, self.layout.height)
    }

    /// Apply one exact small-radius box-blur axis into a distinct page set.
    /// Cropped destinations are cleared before their bounded writes; immutable
    /// input pages supply neighboring rows at page seams.
    pub(crate) fn direct_box_blur_stage(
        &self,
        axis: PrefixAxis,
        radius: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self> {
        if !request_is_bounded(
            self.layout.width,
            self.layout.height,
            self.layout.page_rows,
            radius,
        ) {
            return Err(fail(
                "direct box-blur dimensions or radius exceed its bounded path",
            ));
        }
        if self.pages.len() != self.layout.pages.len()
            || self.layout.pages.is_empty()
            || self.layout.pages.iter().any(|span| {
                span.rows == 0
                    || span.start_row >= self.layout.height
                    || span.start_row.saturating_add(span.rows) > self.layout.height
                    || span.bytes != u64::from(self.layout.width) * u64::from(span.rows)
            })
        {
            return Err(fail("direct box-blur page layout is invalid"));
        }
        if self
            .context
            .device
            .limits()
            .max_storage_buffers_per_shader_stage
            < 4
        {
            return Err(fail(
                "device exposes fewer than four storage buffers per compute stage",
            ));
        }
        if cancelled() {
            return Err(cancelled_error());
        }

        let mut reservation = self.reserve_pages("direct mask box-blur destination pages")?;
        let pipeline = pipeline(&self.context)?;
        let empty = super::empty_storage_buffer(&self.context, "Empty neighboring mask page");
        let destination = self.blank_like("Direct vector mask box-blur destination")?;
        let output_support = self.expand_support_bounds(
            if axis == PrefixAxis::Horizontal {
                radius
            } else {
                0
            },
            if axis == PrefixAxis::Vertical {
                radius
            } else {
                0
            },
        );
        let rows_per_invocation = if axis == PrefixAxis::Vertical { 4 } else { 1 };
        let cropped =
            self.support_requires_crop_with_row_quantum(output_support, rows_per_invocation);
        let axis_value = u32::from(axis == PrefixAxis::Vertical);
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Direct exact packed-mask box blur"),
                });

        for (page_index, output) in destination.iter().enumerate() {
            if cancelled() {
                return Err(cancelled_error());
            }
            if cropped {
                encoder.clear_buffer(output, 0, None);
            }
            let roi = self.roi_for_support(page_index, rows_per_invocation, output_support);
            if roi[2] == 0 || roi[3] == 0 {
                continue;
            }
            let previous = page_index
                .checked_sub(1)
                .and_then(|index| self.pages.get(index))
                .unwrap_or(&empty);
            let current = &self.pages[page_index];
            let next = self.pages.get(page_index + 1).unwrap_or(&empty);
            let params = super::uniform_buffer(
                &self.context,
                "Direct packed-mask box-blur parameters",
                &[
                    self.layout.width,
                    self.layout.height,
                    self.layout.page_rows,
                    page_index as u32,
                    axis_value,
                    radius,
                    0,
                    0,
                    roi[0],
                    roi[1],
                    roi[2],
                    roi[3],
                ],
            );
            let group = self
                .context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Direct packed-mask box-blur resources"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: previous.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: current.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: next.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: output.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: params.as_entire_binding(),
                        },
                    ],
                });
            let timestamp_token = self.context.compute_pass_timestamp_writes("mask/box-blur");
            let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Direct exact packed-u8 box-blur pass"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                roi[2].div_ceil(8),
                roi[3].div_ceil(rows_per_invocation).div_ceil(8),
                1,
            );
        }
        if cancelled() {
            return Err(cancelled_error());
        }
        let submission = self.context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|problem| fail(format!("direct mask box blur did not complete: {problem}")))?;
        if cancelled() {
            return Err(cancelled_error());
        }
        Ok(Self {
            layout: self.layout.clone(),
            context: self.context.clone(),
            time: self.time,
            depth: self.depth,
            hdr: self.hdr,
            pages: destination,
            support_bounds: output_support,
            _reservation: reservation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Time,
        gpu_frame::GpuFrame,
        gpu_mask_pages::GpuMaskPages,
        render::{Image, ImageRole},
    };

    fn test_frame(width: u32, height: u32) -> GpuFrame {
        GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width,
                height,
                time: Time::new(0, 24).unwrap(),
                pixels: vec![[0.0; 4]; width as usize * height as usize],
            },
            32,
            false,
        )
        .unwrap()
    }

    fn reference_box(
        input: &[u8],
        width: usize,
        height: usize,
        radius: usize,
        axis: PrefixAxis,
    ) -> Vec<u8> {
        let mut output = vec![0; input.len()];
        for y in 0..height {
            for x in 0..width {
                let (length, center) = match axis {
                    PrefixAxis::Horizontal => (width, x),
                    PrefixAxis::Vertical => (height, y),
                };
                let start = center.saturating_sub(radius);
                let end = center.saturating_add(radius + 1).min(length);
                let sum = (start..end)
                    .map(|position| {
                        let index = match axis {
                            PrefixAxis::Horizontal => y * width + position,
                            PrefixAxis::Vertical => position * width + x,
                        };
                        u64::from(input[index])
                    })
                    .sum::<u64>();
                let count = end - start;
                output[y * width + x] = ((sum + (count as u64 / 2)) / count as u64) as u8;
            }
        }
        output
    }

    fn write_mask(mask: &GpuMaskPages, bytes: &[u8]) {
        assert_eq!(bytes.len() as u64, mask.layout.total_bytes);
        let row_bytes = mask.layout.width as usize;
        for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
            let start = span.start_row as usize * row_bytes;
            let end = start + span.bytes as usize;
            mask.context.queue.write_buffer(page, 0, &bytes[start..end]);
        }
    }

    fn read_mask(mask: &GpuMaskPages) -> Vec<u8> {
        let context = &mask.context;
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Direct mask blur oracle readback"),
            size: mask.layout.total_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Copy direct mask blur pages for oracle"),
            });
        for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
            encoder.copy_buffer_to_buffer(
                page,
                0,
                &readback,
                u64::from(span.start_row) * u64::from(mask.layout.width),
                span.bytes,
            );
        }
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let result = mapped.to_vec();
        drop(mapped);
        readback.unmap();
        result
    }

    #[test]
    fn direct_box_routing_avoids_large_horizontal_windows_and_unbounded_radii() {
        assert!(prefers_direct_box(PrefixAxis::Horizontal, 12, 1_920, 1_080));
        assert!(!prefers_direct_box(
            PrefixAxis::Horizontal,
            16,
            1_920,
            1_080
        ));
        assert!(prefers_direct_box(PrefixAxis::Vertical, 16, 1_920, 1_080));
        assert!(prefers_direct_box(PrefixAxis::Horizontal, 4, 7_680, 4_320));
        assert!(!prefers_direct_box(PrefixAxis::Horizontal, 8, 7_680, 4_320));
        assert!(!prefers_direct_box(
            PrefixAxis::Horizontal,
            16,
            7_680,
            4_320
        ));
        assert!(prefers_direct_box(PrefixAxis::Vertical, 16, 7_680, 4_320));
        assert!(!prefers_direct_box(
            PrefixAxis::Horizontal,
            17,
            1_920,
            1_080
        ));
        assert!(!prefers_direct_box(PrefixAxis::Vertical, 17, 7_680, 4_320));
    }

    #[test]
    fn direct_box_refuses_unbounded_layouts_before_gpu_allocation() {
        assert!(!request_is_bounded(0, 4, 256, 1));
        assert!(!request_is_bounded(4, 0, 256, 1));
        assert!(!request_is_bounded(5, 4, 256, 1));
        assert!(!request_is_bounded(4, 5, 256, 1));
        assert!(!request_is_bounded(4, 4, 0, 1));
        assert!(!request_is_bounded(4, 4, 256, 0));
        assert!(!request_is_bounded(4, 4, 256, MAX_DIRECT_BOX_RADIUS + 1));
        assert!(!request_is_bounded(4, 4, 16, 16));
        assert!(request_is_bounded(20, 4_100, 4_096, MAX_DIRECT_BOX_RADIUS));
    }

    #[test]
    #[ignore = "requires native GPU; exact byte oracle for bounded direct packed-mask box blur"]
    fn direct_box_matches_independent_clipped_integer_oracle_through_page_seam() -> Result<()> {
        let template = test_frame(5, 1_025);
        let source = GpuMaskPages::allocate(&template, MAX_DIRECT_BOX_RADIUS, 0)?;
        assert_eq!(source.layout.width, 20);
        assert_eq!(source.layout.height, 4_100);
        assert_eq!(source.layout.page_rows, 4_096);
        assert_eq!(source.layout.pages.len(), 2);

        let byte_count = source.layout.total_bytes as usize;
        let width = source.layout.width as usize;
        let height = source.layout.height as usize;
        let input = (0..byte_count)
            .map(|index| match index % 17 {
                0 => 0,
                1 => 255,
                _ => ((index * 73 + index / 19 + index / width * 11) % 256) as u8,
            })
            .collect::<Vec<_>>();
        write_mask(&source, &input);

        for axis in [PrefixAxis::Horizontal, PrefixAxis::Vertical] {
            for radius in [1usize, 2, 4, 8, 12, 16] {
                let result = source.direct_box_blur_stage(axis, radius as u32, &|| false)?;
                assert_eq!(
                    read_mask(&result),
                    reference_box(&input, width, height, radius, axis),
                    "axis={axis:?}, radius={radius}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; compares completed direct and prefix box stages at bounded radii"]
    fn native_gpu_profile_direct_box_radius_thresholds() -> Result<()> {
        use std::time::Instant;

        let template = test_frame(480, 270);
        let source = GpuMaskPages::allocate(&template, MAX_DIRECT_BOX_RADIUS, 0)?;
        let byte_count = source.layout.total_bytes as usize;
        let input = (0..byte_count)
            .map(|index| ((index * 37 + index / 19 + 11) % 256) as u8)
            .collect::<Vec<_>>();
        write_mask(&source, &input);

        for axis in [PrefixAxis::Horizontal, PrefixAxis::Vertical] {
            for radius in [1u32, 4, 8, 12, 16] {
                let direct_warmup = source.direct_box_blur_stage(axis, radius, &|| false)?;
                let prefix_warmup = source.build_prefix(axis, &|| false)?;
                let box_warmup = source.box_blur_stage(&prefix_warmup, radius, &|| false)?;
                drop((direct_warmup, prefix_warmup, box_warmup));

                let mut direct_ms = Vec::with_capacity(5);
                let mut prefix_ms = Vec::with_capacity(5);
                for _ in 0..5 {
                    let started = Instant::now();
                    let direct = source.direct_box_blur_stage(axis, radius, &|| false)?;
                    direct_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                    drop(direct);

                    let started = Instant::now();
                    let prefix = source.build_prefix(axis, &|| false)?;
                    let boxed = source.box_blur_stage(&prefix, radius, &|| false)?;
                    prefix_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                    drop((prefix, boxed));
                }
                direct_ms.sort_by(f64::total_cmp);
                prefix_ms.sort_by(f64::total_cmp);
                eprintln!(
                    "DIRECT_BOX_THRESHOLD axis={axis:?} radius={radius} direct_completed_ms={:.3} prefix_completed_ms={:.3}",
                    direct_ms[direct_ms.len() / 2],
                    prefix_ms[prefix_ms.len() / 2],
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; measures radius 8/16 at actual HD and UHD supersampled mask extents"]
    fn native_gpu_profile_direct_box_hd_uhd_workload_thresholds() -> Result<()> {
        use std::time::Instant;

        for (label, output_width, output_height) in
            [("HD-output", 1_920, 1_080), ("4K-output", 3_840, 2_160)]
        {
            let template = test_frame(output_width, output_height);
            let source = GpuMaskPages::allocate(&template, MAX_DIRECT_BOX_RADIUS, 0)?;
            let packed_bytes = source.layout.total_bytes as usize;
            let input = (0..packed_bytes)
                .map(|index| ((index * 37 + index / 19 + 11) % 256) as u8)
                .collect::<Vec<_>>();
            write_mask(&source, &input);
            eprintln!(
                "DIRECT_BOX_WORKLOAD label={label} output={}x{} packed={}x{} bytes={packed_bytes}",
                output_width, output_height, source.layout.width, source.layout.height,
            );

            for axis in [PrefixAxis::Horizontal, PrefixAxis::Vertical] {
                for radius in [1u32, 2, 4, 8, 16] {
                    let direct_warmup = source.direct_box_blur_stage(axis, radius, &|| false)?;
                    let prefix_warmup = source.build_prefix(axis, &|| false)?;
                    let box_warmup = source.box_blur_stage(&prefix_warmup, radius, &|| false)?;
                    drop((direct_warmup, prefix_warmup, box_warmup));

                    let mut direct_ms = Vec::with_capacity(3);
                    let mut prefix_ms = Vec::with_capacity(3);
                    for _ in 0..3 {
                        let started = Instant::now();
                        let direct = source.direct_box_blur_stage(axis, radius, &|| false)?;
                        direct_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                        drop(direct);

                        let started = Instant::now();
                        let prefix = source.build_prefix(axis, &|| false)?;
                        let boxed = source.box_blur_stage(&prefix, radius, &|| false)?;
                        prefix_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                        drop((prefix, boxed));
                    }
                    direct_ms.sort_by(f64::total_cmp);
                    prefix_ms.sort_by(f64::total_cmp);
                    eprintln!(
                        "DIRECT_BOX_WORKLOAD axis={axis:?} radius={radius} direct_completed_ms={:.3} prefix_completed_ms={:.3}",
                        direct_ms[1],
                        prefix_ms[1],
                    );
                }
            }
        }
        Ok(())
    }
}
