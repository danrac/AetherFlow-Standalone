//! Opt-in cache. Projects can request reads, only the host chooses a cache
//! root and authorizes writes. Invalid/missing entries are live-rendered.
use crate::{
    document::{Document, Effect, Time},
    error,
    gpu_context::GpuContext,
    gpu_frame::GpuFrame,
    Result,
};
use std::{fs, io::Write, path::PathBuf, sync::Arc};
pub const CONTROLS: &[crate::particles3d::Control] = &[
    ("freeze_state", "Use baked simulation", 0., 0., 1.),
    ("freeze_frame", "Use baked composition", 0., 0., 1.),
];
fn fail(e: impl ToString) -> crate::Error {
    error("ATMOS_CACHE", "atmosphere", &e.to_string())
}
pub fn root() -> Option<PathBuf> {
    std::env::var_os("AETHERFLOW_ATMOS_CACHE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| crate::app_profile::local_test_path("AtmosCache"))
}
thread_local! {
    static OPERATION:std::cell::RefCell<String>=const {std::cell::RefCell::new(String::new())};
}
pub fn operation() -> String {
    OPERATION.with(|op| op.borrow().clone())
}
/// Only a host job can authorize cache creation. Never leak a bake flag to
/// concurrent Studio preview or export threads.
pub fn bake_range(
    doc: &Document,
    op: &str,
    first: i64,
    last: i64,
    cancelled: &dyn Fn() -> bool,
    progress: impl Fn(i64),
) -> Result<()> {
    if !matches!(
        op,
        "bake-frame" | "bake-state" | "rebuild-state" | "rebuild-frame"
    ) || root().is_none()
    {
        return Err(fail("Select an atmosphere cache directory and operation"));
    }
    let c = doc.composition();
    if first < 0 || last < first || last >= crate::evaluate::frame_count(c)? {
        return Err(fail("Invalid frame range"));
    }
    if op.ends_with("-frame")
        && (doc.assets.iter().any(|asset| asset.path.is_some())
            || c.width as u64 * c.height as u64 > 4194304)
    {
        return Err(fail(
            "Frame bake supports self-contained compositions up to 4 MP",
        ));
    }
    if !c.layers.iter().any(|l| {
        l.visible
            && l.effects
                .iter()
                .any(|e| e.enabled && (matches!(e.kind.as_str(), "particles3d" | "density3d" | "density_instance") || (e.kind==crate::rain_glass::KIND && op.ends_with("-frame"))))
    }) {
        return Err(fail(
            "Open the composition containing an active atmosphere effect",
        ));
    }
    struct Reset(String);
    impl Drop for Reset {
        fn drop(&mut self) {
            OPERATION.with(|o| o.replace(std::mem::take(&mut self.0)));
        }
    }
    let _reset = Reset(OPERATION.with(|o| o.replace(op.to_owned())));
    for f in first..=last {
        crate::render::check_cancelled(cancelled)?;
        let t = crate::evaluate::frame_time(c, f)?;
        let frame = crate::render::at_time_gpu_cancelable(doc, t, cancelled)?;
        frame.wait_for_gpu_completion()?;
        progress(f);
    }
    Ok(())
}
pub(crate) struct Entry {
    path: PathBuf,
    pub bake: bool,
}
impl Entry {
    pub fn new(kind: &str, key: &[u8], enabled: bool) -> Option<Self> {
        let op = operation();
        let bake = op == format!("bake-{kind}") || op == format!("rebuild-{kind}");
        if !enabled && !bake {
            return None;
        }
        let hash = crate::creative_knowledge::content_sha256(key);
        Some(Self {
            path: root()?.join(format!("v1-{kind}-{hash}.bin")),
            bake,
        })
    }
    pub fn load(&self, n: usize) -> Option<Vec<u8>> {
        if operation().starts_with("rebuild-") && self.bake {
            return None;
        }
        if fs::metadata(&self.path).ok()?.len() != n as u64 + 32 {
            return None;
        }
        let mut data = fs::read(&self.path).ok()?;
        if data.len() != n + 32 || data[n..] != crate::particle_bake::sha256(&data[..n]) {
            return None;
        }
        data.truncate(n);
        if std::env::var_os("AF_DENSITY_PROFILE").is_some() {
            eprintln!("cache hit {}", self.path.display());
        }
        Some(data)
    }
    pub fn save(&self, data: &[u8]) -> Result<()> {
        if !self.bake {
            return Ok(());
        }
        fs::create_dir_all(self.path.parent().unwrap()).map_err(fail)?;
        let tmp = self.path.with_extension(uuid::Uuid::new_v4().to_string());
        let mut f = fs::File::create_new(&tmp).map_err(fail)?;
        let result = (|| {
            f.write_all(data)?;
            f.write_all(&crate::particle_bake::sha256(data))?;
            f.sync_all()?;
            fs::rename(&tmp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result.map_err(fail)
    }
}
pub(crate) fn read_buffer(ctx: &GpuContext, source: &wgpu::Buffer, n: u64) -> Result<Vec<u8>> {
    let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Atmosphere bake"),
        size: n,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, 0, &buffer, 0, n);
    let idx = ctx.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    ctx.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(idx),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(fail)?;
    rx.recv().map_err(fail)?.map_err(fail)?;
    let data = buffer.slice(..).get_mapped_range().map_err(fail)?.to_vec();
    Ok(data)
}
fn layout(texture: &wgpu::Texture) -> wgpu::TexelCopyBufferLayout {
    let bpp = if texture.dimension() == wgpu::TextureDimension::D3 {
        8
    } else {
        16
    };
    wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some((texture.width() * bpp).div_ceil(256) * 256),
        rows_per_image: Some(texture.height()),
    }
}
pub(crate) fn store_texture(ctx: &GpuContext, tex: &wgpu::Texture, entry: &Entry) -> Result<()> {
    let layout = layout(tex);
    let size = layout.bytes_per_row.unwrap() as u64
        * tex.height() as u64
        * tex.depth_or_array_layers() as u64;
    let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Atmosphere staging"),
        size,
        usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout,
        },
        tex.size(),
    );
    ctx.queue.submit([encoder.finish()]);
    entry.save(&read_buffer(ctx, &buffer, size)?)
}
pub(crate) fn restore(ctx: &GpuContext, tex: &wgpu::Texture, entry: &Entry) -> bool {
    let layout = layout(tex);
    let n = layout.bytes_per_row.unwrap() as usize
        * tex.height() as usize
        * tex.depth_or_array_layers() as usize;
    if let Some(data) = entry.load(n) {
        ctx.queue
            .write_texture(tex.as_image_copy(), &data, layout, tex.size());
        true
    } else {
        false
    }
}
pub fn enabled(e: &Effect, k: &str) -> bool {
    e.params.get(k) == Some(&1.)
}
pub(crate) fn cached_frame(
    doc: &Document,
    time: Time,
    divisor: u32,
    live: impl FnOnce() -> Result<GpuFrame>,
) -> Result<GpuFrame> {
    let c = doc.composition();
    let mut effects = c
        .layers
        .iter()
        .flat_map(|l| l.effects.iter())
        .filter(|e| e.enabled && matches!(e.kind.as_str(), "particles3d" | "density3d" | "density_instance" | "rain_glass"))
        .peekable();
    if effects.peek().is_none() || root().is_none() || operation().ends_with("-state") {
        return live();
    }
    let enabled = effects.any(|e| enabled(e, "freeze_frame"));
    if !enabled && !operation().ends_with("-frame") {
        return live();
    }
    // Restrict the preview cache to self-contained comps. External media can
    // change without a document revision and would need a separate fingerprint.
    if doc.assets.iter().any(|asset| asset.path.is_some()) {
        return live();
    }
    let mut snapshot = doc.clone();
    // Studio preview specifies the active composition explicitly, even for the default one.
    snapshot.active_composition=Some(c.id.clone());
    for l in snapshot
        .compositions
        .iter_mut()
        .flat_map(|c| c.layers.iter_mut())
    {
        for e in &mut l.effects {
            if matches!(e.kind.as_str(), "particles3d" | "density3d" | "density_instance" | "rain_glass") {
                e.params.remove("freeze_state");
                e.params.remove("freeze_frame");
            }
        }
    }
    let mut key = serde_json::to_vec(&(
        if doc.compositions.iter().any(|c| c.layers.iter().any(|l| l.effects.iter().any(|e| e.kind==crate::rain_glass::KIND && e.params.get("flow_coupling").copied().unwrap_or(0.)>0.))) {"glass-flow-v1"} else if doc.compositions.iter().any(|c|c.layers.iter().any(|l|l.effects.iter().any(|e|e.kind==crate::rain_glass::KIND))) {"glass-optics-v2"} else {"atmosphere-render-v3"},
        snapshot,
        time,
        divisor,
        c.id.as_str(),
        crate::render::viewport_projection(doc),
    ))
    .map_err(fail)?;
    if crate::scene_render_settings::preview_cache_domain(doc) { key.extend_from_slice(b"\0preview-render-engine-v1"); }
    let Some(entry) = Entry::new("frame", &key, enabled) else {
        return live();
    };
    let ctx = crate::gpu_context::shared().map_err(fail)?;
    let w = c.width.div_ceil(divisor);
    let h = c.height.div_ceil(divisor);
    if w as u64 * h as u64 > 4194304 {
        return live();
    }
    let tex = Arc::new(crate::gpu_frame::create_frame_texture(
        &ctx,
        w,
        h,
        "Frozen atmosphere",
    ));
    if restore(&ctx, &tex, &entry) {
        return GpuFrame::from_texture(
            ctx,
            tex,
            w,
            h,
            time,
            crate::render::ImageRole::Color,
            crate::precision::depth(doc) as u8,
            crate::precision::hdr(doc),
        );
    }
    let frame = live()?;
    if entry.bake {
        store_texture(&ctx, frame.texture(), &entry)?
    }
    Ok(frame)
}
