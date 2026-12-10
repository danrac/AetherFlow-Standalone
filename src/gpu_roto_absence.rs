//! Validate an explicitly evidenced empty selection and produce transparent
//! Luma16 coverage on the shared GPU. Nonempty selections fail; this is never
//! a fallback for failed refinement or uncertain model output.
use crate::{error, gpu_context, Result};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct Params { count: u32, words: u32, pad0: u32, pad1: u32 }
@group(0) @binding(0) var<storage,read> selection: array<u32>;
@group(0) @binding(1) var<storage,read_write> alpha: array<u32>;
@group(0) @binding(2) var<storage,read_write> status: atomic<u32>;
@group(0) @binding(3) var<uniform> p: Params;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
 if gid.x >= p.words { return; }
 for (var k=0u;k<2u;k+=1u) {
  let i=gid.x*2u+k;
  if i<p.count && ((selection[i/4u] >> (8u*(i%4u))) & 255u)!=0u {
   atomicOr(&status,1u);
  }
 }
 alpha[gid.x]=0u;
}
"#;

pub fn alpha16(width: u32, height: u32, selection: &[u8], cancel: &AtomicBool) -> Result<Vec<u8>> {
    let fail = |code, message: &str| error(code, "gpu-roto-absence", message);
    if width == 0
        || height == 0
        || width > 512
        || height > 512
        || selection.len() as u64 != u64::from(width) * u64::from(height)
    {
        return Err(fail("INVALID_IMAGE", "invalid absent selection extent"));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "absence validation cancelled"));
    }
    let context = gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", &e))?;
    let device = &context.device;
    let count = width * height;
    let words = count.div_ceil(2);
    let output_bytes = u64::from(words) * 4;
    let mut input = selection.to_vec();
    input.resize(input.len().next_multiple_of(4), 0);
    let mut reservation = context.reserve_transient(
        input.len() as u64 + output_bytes * 2 + 24,
        "Roto absent alpha",
    )?;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Roto absence validation"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("Roto transparent alpha"),
        layout: None,
        module: &shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let raw = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto absent selection bytes"),
        contents: &input,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let alpha = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto transparent alpha GPU words"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let status = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto absent validation flag"),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let params: [u8; 16] = [count, words, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>()
        .try_into()
        .expect("fixed absence ABI");
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto absence extent"),
        contents: &params,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Roto absence bindings"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: raw.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: alpha.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: status.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: uniform.as_entire_binding(),
            },
        ],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto absent alpha scalar transfer"),
        size: output_bytes + 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Roto absent alpha validation"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Roto absence check"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(words.div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&alpha, 0, &readback, 0, output_bytes);
    encoder.copy_buffer_to_buffer(&status, 0, &readback, output_bytes, 4);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK", &e.to_string()))?;
    rx.recv_timeout(Duration::from_secs(30))
        .map_err(|e| fail("GPU_READBACK", &e.to_string()))?
        .map_err(|e| fail("GPU_READBACK", &e.to_string()))?;
    if cancel.load(Ordering::Acquire) {
        readback.unmap();
        return Err(fail("CANCELLED", "absence validation cancelled"));
    }
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK", &e.to_string()))?;
    let flag = u32::from_le_bytes(
        mapped[output_bytes as usize..]
            .try_into()
            .expect("fixed status word"),
    );
    let result = if flag == 0 {
        Ok(mapped[..count as usize * 2].to_vec())
    } else {
        Err(fail(
            "ROTO_ABSENCE_INVALID",
            "absence evidence contains selected pixels",
        ))
    };
    drop(mapped);
    readback.unmap();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_bad_absence_extents_before_gpu() {
        let c = AtomicBool::new(false);
        assert!(alpha16(0, 1, &[], &c).is_err());
        assert!(alpha16(513, 1, &[0; 513], &c).is_err());
        assert!(alpha16(2, 2, &[0; 3], &c).is_err());
    }
    #[test]
    #[ignore = "requires native GPU; independent empty-matte byte oracle and nonempty refusal"]
    fn native_absence_validates_each_selection_byte() {
        let c = AtomicBool::new(false);
        for (w, h) in [(1, 1), (3, 5), (512, 288)] {
            let mut mask = vec![0; (w * h) as usize];
            assert_eq!(
                alpha16(w, h, &mask, &c).unwrap(),
                vec![0; (w * h * 2) as usize]
            );
            for i in [0, mask.len() / 2, mask.len() - 1] {
                mask[i] = 255;
                assert_eq!(
                    alpha16(w, h, &mask, &c).unwrap_err().code,
                    "ROTO_ABSENCE_INVALID"
                );
                mask[i] = 0;
            }
        }
        assert_eq!(
            alpha16(1, 1, &[0], &AtomicBool::new(true))
                .unwrap_err()
                .code,
            "CANCELLED"
        );
    }
}
