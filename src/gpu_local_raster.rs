//! Isolated producer implementation for the *actual* Review24 compact GPU
//! raster packet ABI (112 words per record). Scoped native diagnostic only.
//! A caller must independently qualify rigid/fully-front/no-map-tangents
//! admission, stable material/UV/face ordering and all buffer identities.
use crate as af;
use std::{ops::Range, sync::Arc};
use wgpu::util::DeviceExt;

const SHADER: &str = include_str!("../shaders/local_instance_packets.wgsl");
pub const RECORD_WORDS: usize = 112;
// Indexed source/raster addressing is already full u32. This independent
// source+transformed vertex bound covers wider visible plans without
// changing the importer or any procedural modeling topology limit.
const MAX_VERTICES: usize = crate::mograph3d::MAX_TRANSFORMED_VERTICES;
const MAX_FACES: usize = crate::gpu_scene::MAX_VISIBLE_RASTER_TRIANGLES;
const MAX_INSTANCES: usize = crate::mograph3d::MAX_GROUP_INSTANCES;
const DESCRIPTOR_BYTES: u64 = crate::mograph3d::NATIVE_PLACEMENT_DESCRIPTOR_BYTES as u64;
const MATRIX_BYTES: u64 = 96;

#[derive(Clone)]
pub struct Source {
    pub geometry: Arc<af::media::MeshGeometry>,
    pub imported_normals: Option<Arc<af::media::CornerNormals>>,
}
impl Source {
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.geometry, &other.geometry)
            && match (&self.imported_normals, &other.imported_normals) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
    pub(crate) fn weak(&self) -> WeakSource {
        WeakSource {
            geometry: Arc::downgrade(&self.geometry),
            normals: self.imported_normals.as_ref().map(Arc::downgrade),
        }
    }
}
pub(crate) struct WeakSource {
    geometry: std::sync::Weak<af::media::MeshGeometry>,
    normals: Option<std::sync::Weak<af::media::CornerNormals>>,
}
impl WeakSource {
    pub(crate) fn alive(&self) -> bool {
        self.geometry.strong_count() > 0
            && self.normals.as_ref().is_none_or(|n| n.strong_count() > 0)
    }
    pub(crate) fn matches(&self, source: &Source) -> bool {
        self.geometry
            .upgrade()
            .is_some_and(|g| Arc::ptr_eq(&g, &source.geometry))
            && match (&self.normals, &source.imported_normals) {
                (None, None) => true,
                (Some(a), Some(b)) => a.upgrade().is_some_and(|a| Arc::ptr_eq(&a, b)),
                _ => false,
            }
    }
}
// Default enabled only inside the existing fully-front reduced GPU
// projection path (scene3d additionally checks actual rigid eligibility).
// Explicit diagnostic scopes force either path for matched native tests.
thread_local! {static LOCAL_DIAGNOSTIC:std::cell::Cell<Option<bool>>=const{std::cell::Cell::new(None)};}
pub(crate) const UNAVAILABLE:&str="LOCAL_INSTANCE_UNAVAILABLE";
pub(crate) fn unavailable(e:impl std::fmt::Display)->crate::Error{
    crate::error(UNAVAILABLE,"local instance preview",&e.to_string())
}
pub(crate) fn active()->bool{LOCAL_DIAGNOSTIC.with(|v|v.get().unwrap_or(true))}
pub(crate) fn explicit_diagnostic()->bool{LOCAL_DIAGNOSTIC.with(|v|v.get().is_some())}
// Scoped failure injection only for native fallback regression; no project
// or UI control and not an alternative render path.
thread_local! {static REFUSE_LOCAL:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(crate) fn forced_refusal()->bool{REFUSE_LOCAL.with(|v|v.get())}
pub(crate) fn refusal_diagnostic<T>(f:impl FnOnce()->T)->T{
    struct Guard(bool);
    impl Drop for Guard{fn drop(&mut self){REFUSE_LOCAL.with(|v|v.set(self.0));}}
    let _guard=Guard(REFUSE_LOCAL.with(|v|v.replace(true)));
    f()
}
pub(crate) fn diagnostic<T>(enabled:bool,f:impl FnOnce()->T)->T{
    struct Guard(Option<bool>);
    impl Drop for Guard{fn drop(&mut self){LOCAL_DIAGNOSTIC.with(|v|v.set(self.0));}}
    let _guard=Guard(LOCAL_DIAGNOSTIC.with(|v|v.replace(Some(enabled))));
    f()
}
/// Capture the exact evaluated native affine from its sampled linear basis.
/// The old world stream is still built for secondary rays and serves as the
/// admission oracle: refuse ill-conditioned, excessive f32 error, or
/// non-affine cases before constructing any local-template identity.
pub(crate) fn qualified_affine(
    origin: [f64; 3],
    basis: [[f64; 3]; 3],
    source: &af::media::MeshGeometry,
    world: &[[f64; 3]],
) -> Option<([[f32; 4]; 3], [[f32; 4]; 3])> {
    if source.0.len() != world.len() || source.0.is_empty() {
        return None;
    }
    let c = [
        cross(basis[1], basis[2]),
        cross(basis[2], basis[0]),
        cross(basis[0], basis[1]),
    ];
    let det: f64 = (0..3).map(|i| basis[0][i] * c[0][i]).sum();
    let norm = |m: [[f64; 3]; 3]| {
        m.iter()
            .map(|v| v.iter().map(|x| x * x).sum::<f64>().sqrt())
            .fold(0., f64::max)
    };
    if !det.is_finite() || det == 0. || norm(basis) * norm(c) / det.abs() > 1e6 {
        return None;
    }
    let rows: [[f32; 4]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if j == 3 {
                origin[i] as f32
            } else {
                basis[j][i] as f32
            }
        })
    });
    let cofactor: [[f32; 4]; 3] =
        std::array::from_fn(|i| std::array::from_fn(|j| if j == 3 { 0. } else { c[j][i] as f32 }));
    if rows
        .iter()
        .chain(cofactor.iter())
        .flatten()
        .any(|v| !v.is_finite())
    {
        return None;
    }
    // Guard the difference between exact authored computation, affine
    // reconstruction and conservative 4-term GPU single-precision dot.
    // This is admission only, not optical equivalence or a change to bias.
    for (v, w) in source.0.iter().zip(world) {
        for i in 0..3 {
            let exact = origin[i] + (0..3).map(|j| basis[j][i] * v[j] as f64).sum::<f64>();
            if !exact.is_finite() || (exact - w[i]).abs() > 1e-8 {
                return None;
            }
            let x =
                rows[i][3] as f64 + (0..3).map(|j| rows[i][j] as f64 * v[j] as f64).sum::<f64>();
            let amp = rows[i][3].abs() as f64
                + (0..3)
                    .map(|j| (rows[i][j] as f64 * v[j] as f64).abs())
                    .sum::<f64>();
            if (x - w[i]).abs() + 8. * f32::EPSILON as f64 * amp > 0.001 {
                return None;
            }
        }
    }
    Some((rows, cofactor))
}
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) sources: Vec<Source>,
    pub(crate) placements: Vec<Placement>,
}
impl Plan {
    pub(crate) fn add(
        &mut self,
        source: &Source,
        range: Range<usize>,
        rows: [[f32; 4]; 3],
        cofactors: [[f32; 4]; 3],
    ) -> Result<(), String> {
        if range.len() != source.geometry.1.len() {
            return Err("local instance face range no longer equals indexed source".into());
        }
        let idx = self
            .sources
            .iter()
            .position(|s| s.same(source))
            .unwrap_or_else(|| {
                let i = self.sources.len();
                self.sources.push(source.clone());
                i
            });
        self.placements.push(Placement {
            source: idx,
            raster_start: range.start,
            rows,
            cofactors,
        });
        Ok(())
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }
    /// Add additional immutable/source, transformed scratch and descriptors
    /// to existing resource-budget accounting. One retained producer only.
    pub(crate) fn extra_bytes(&self) -> u64 {
        let source = self
            .sources
            .iter()
            .map(|s| s.geometry.0.len() as u64 * 16 + s.geometry.1.len() as u64 * 64)
            .sum::<u64>();
        let scratch = self
            .placements
            .iter()
            .map(|p| self.sources[p.source].geometry.0.len() as u64 * 16 + DESCRIPTOR_BYTES)
            .sum::<u64>();
        source.saturating_add(scratch)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub source: usize,       // indexes immutable Source blocks; duplicates share it
    pub raster_start: usize, // exact visible packet order from host planner
    pub rows: [[f32; 4]; 3],
    pub cofactors: [[f32; 4]; 3],
}
#[derive(Clone, Copy)]
struct SourceRange {
    vertex: usize,
    vertices: usize,
    face: usize,
    faces: usize,
}

fn fbytes(f: impl IntoIterator<Item = f32>) -> Vec<u8> {
    f.into_iter().flat_map(f32::to_le_bytes).collect()
}
fn u(v: usize) -> u32 {
    u32::try_from(v).expect("validated bounded source count")
}
fn source_range(range: SourceRange) -> [u32; 4] {
    [
        u(range.vertex),
        u(range.vertices),
        u(range.face),
        u(range.faces),
    ]
}
fn matrix_bytes(p: Placement) -> Vec<u8> {
    fbytes(p.rows.into_iter().chain(p.cofactors).flatten())
}
fn descriptor_bytes(p: Placement, source: SourceRange, world_start: usize) -> Vec<u8> {
    let mut bytes = matrix_bytes(p);
    bytes.extend(
        source_range(source)
            .into_iter()
            .chain([u(world_start), u(p.raster_start), 0, 0])
            .flat_map(u32::to_le_bytes),
    );
    assert_eq!(bytes.len(), DESCRIPTOR_BYTES as usize);
    bytes
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn finite(p: Placement) -> bool {
    p.rows
        .into_iter()
        .chain(p.cofactors)
        .flatten()
        .all(f32::is_finite)
}
fn check_target(
    placements: &[Placement],
    ranges: &[SourceRange],
    raster_count: usize,
) -> Result<Vec<usize>, String> {
    if raster_count == 0
        || raster_count > MAX_FACES
        || placements.is_empty()
        || placements.len() > MAX_INSTANCES
    {
        return Err("invalid local-raster plan count".into());
    }
    let mut out_ranges: Vec<Range<usize>> = Vec::new();
    let mut world = 0usize;
    let mut offsets = Vec::new();
    for p in placements {
        let range = ranges
            .get(p.source)
            .ok_or("local-raster source index out of range")?;
        if !finite(*p) {
            return Err("nonfinite local-raster matrix".into());
        }
        let end = p
            .raster_start
            .checked_add(range.faces)
            .ok_or("raster range overflow")?;
        if end > raster_count {
            return Err("local-raster packet ranges overlap or overflow".into());
        }
        out_ranges.push(p.raster_start..end);
        offsets.push(world);
        world = world
            .checked_add(range.vertices)
            .ok_or("world indexed range overflow")?;
        if world > MAX_VERTICES {
            return Err("local-raster transformed vertex budget exceeded".into());
        }
    }
    // A sorted half-open interval check replaces quadratic comparison;
    // stable authored placement/packet order is never changed.
    out_ranges.sort_unstable_by_key(|r|r.start);
    if out_ranges.windows(2).any(|r|r[0].end>r[1].start){
        return Err("local-raster packet ranges overlap or overflow".into());
    }
    Ok(offsets)
}

/// Validate source and transformed counts and actual adapter binding/
    /// dispatch bounds before allocating source byte vectors.
fn preflight_local_plan(sources:&[Source],placements:&[Placement],raster_count:usize,limits:&wgpu::Limits)->Result<(),String>{
    if sources.is_empty()||sources.len()>MAX_INSTANCES{return Err("invalid immutable source count".into())}
    let mut ranges=Vec::with_capacity(sources.len());
    let(mut vertices,mut faces)=(0usize,0usize);
    for source in sources{
        let(v,f)=(source.geometry.0.len(),source.geometry.1.len());
        if v==0||f==0{return Err("empty local indexed geometry".into())}
        ranges.push(SourceRange{vertex:vertices,vertices:v,face:faces,faces:f});
        vertices=vertices.checked_add(v).ok_or("local source vertex sum overflow")?;
        faces=faces.checked_add(f).ok_or("local source face sum overflow")?;
        if vertices>MAX_VERTICES||faces>MAX_FACES{return Err("expanded local source count limit".into())}
    }
    let offsets=check_target(placements,&ranges,raster_count)?;
    let last=placements.last().ok_or("missing local placement")?;
    let world=offsets.last().copied().unwrap_or(0).checked_add(ranges[last.source].vertices).ok_or("local world count overflow")?;
    let byte_limit=u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
    for (count,stride) in [(vertices,16u64),(faces,64u64),(placements.len(),DESCRIPTOR_BYTES),(world,16u64)]{
        if (count as u64).checked_mul(stride).is_none_or(|n|n>byte_limit){return Err("local raster buffer exceeds adapter storage/buffer limit".into())}
    }
    let groups=placements.iter().map(|p|ranges[p.source].vertices.max(ranges[p.source].faces).div_ceil(64)).max().unwrap_or(0);
    let max=limits.max_compute_workgroups_per_dimension as usize;
    if groups>max||placements.len()>max{return Err("local raster dispatch exceeds adapter workgroup limit".into())}
    Ok(())
}

pub struct LocalPacketProducer {
    // Held independently of the mutable output packet, so repeated dispatches
    // cannot transform an already transformed vertex or re-upload source data.
    _sources: Vec<Source>,
    ranges: Vec<SourceRange>,
    placements: Vec<Placement>,
    _world_offsets: Vec<usize>,
    local_vertices: wgpu::Buffer,
    local_faces: wgpu::Buffer,
    instances: wgpu::Buffer,
    transformed: wgpu::Buffer,
    vertex_pipeline: wgpu::ComputePipeline,
    face_pipeline: wgpu::ComputePipeline,
    vertex_groups: u32,
    face_groups: u32,
    raster_count: usize,
    pub source_upload_bytes: usize,
    pub descriptor_upload_bytes: usize,
}
impl LocalPacketProducer {
    pub fn new(
        ctx: &af::gpu_context::GpuContext,
        sources: Vec<Source>,
        placements: Vec<Placement>,
        raster_count: usize,
    ) -> Result<Self, String> {
        preflight_local_plan(&sources,&placements,raster_count,&ctx.device.limits())?;
        // Prevent duplicate source block allocation within one plan. Identity
        // includes corner-normal recipe, not just equivalent numeric shapes.
        if sources.is_empty() || sources.len() > MAX_INSTANCES {
            return Err("invalid immutable source count".into());
        }
        let mut vertex_bytes = Vec::new();
        let mut face_bytes = Vec::new();
        let mut ranges = Vec::new();
        for (index, s) in sources.iter().enumerate() {
            if sources[..index].iter().any(|old| {
                Arc::ptr_eq(&old.geometry, &s.geometry)
                    && match (&old.imported_normals, &s.imported_normals) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    }
            }) {
                return Err(
                    "duplicate local source block; placements must share source identity".into(),
                );
            }
            let mesh = &s.geometry;
            let range = SourceRange {
                vertex: vertex_bytes.len() / 16,
                vertices: mesh.0.len(),
                face: face_bytes.len() / 64,
                faces: mesh.1.len(),
            };
            if range.vertices == 0
                || range.faces == 0
                || range
                    .vertex
                    .checked_add(range.vertices)
                    .is_none_or(|v| v > MAX_VERTICES)
                || range
                    .face
                    .checked_add(range.faces)
                    .is_none_or(|f| f > MAX_FACES)
                || mesh.0.iter().flatten().any(|v| !v.is_finite())
                || s.imported_normals
                    .as_ref()
                    .is_some_and(|n| n.len() != range.faces)
            {
                return Err("invalid local indexed geometry or normals".into());
            }
            for p in &mesh.0 {
                vertex_bytes.extend(p.iter().copied().chain([1.]).flat_map(f32::to_le_bytes));
            }
            for (idx, face) in mesh.1.iter().enumerate() {
                if face.iter().any(|i| *i >= range.vertices) {
                    return Err("local face index out of range".into());
                }
                let imported = s.imported_normals.as_ref().and_then(|n| n[idx]);
                let p = face.map(|j| mesh.0[j].map(f64::from));
                let e1 = std::array::from_fn(|i| p[1][i] - p[0][i]);
                let e2 = std::array::from_fn(|i| p[2][i] - p[0][i]);
                let normals = imported
                    .unwrap_or([cross(e1, e2); 3])
                    .map(|n| n.map(|v| v as f32));
                if normals.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("nonfinite local face normal".into());
                }
                face_bytes.extend(
                    face.map(u)
                        .into_iter()
                        .chain([u32::from(imported.is_some())])
                        .flat_map(u32::to_le_bytes),
                );
                for n in normals {
                    face_bytes.extend(n.into_iter().chain([0.]).flat_map(f32::to_le_bytes));
                }
            }
            ranges.push(range);
        }
        let offsets = check_target(&placements, &ranges, raster_count)?;
        let world = placements
            .iter()
            .map(|p| ranges[p.source].vertices)
            .sum::<usize>();
        let mut descriptors = Vec::with_capacity(placements.len() * DESCRIPTOR_BYTES as usize);
        for (p, offset) in placements.iter().zip(&offsets) {
            descriptors.extend(descriptor_bytes(*p, ranges[p.source], *offset));
        }
        let limit = ctx.device.limits().max_storage_buffer_binding_size as usize;
        if [
            vertex_bytes.len(),
            face_bytes.len(),
            descriptors.len(),
            world * 16,
        ]
        .into_iter()
        .any(|n| n > limit)
        {
            return Err("local raster buffer exceeds storage binding limit".into());
        }
        let _pipeline_guard = ctx
            .pipeline_lock
            .lock()
            .map_err(|_| "local instance pipeline lock poisoned")?;
        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Rigid indexed production packet producer"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = |name| {
            ctx.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(name),
                    layout: None,
                    module: &module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    cache: None,
                })
        };
        let vertex_pipeline = pipeline("transform_local_vertices");
        let face_pipeline = pipeline("gather_local_raster_faces");
        let init = |label, contents: &[u8], usage| {
            ctx.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
        };
        let local_vertices = init(
            "Immutable local source positions",
            &vertex_bytes,
            wgpu::BufferUsages::STORAGE,
        );
        let local_faces = init(
            "Immutable local face indices and normals",
            &face_bytes,
            wgpu::BufferUsages::STORAGE,
        );
        let instances = init(
            "Mutable affine instance descriptors",
            &descriptors,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let transformed = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Distinct transformed indexed world positions"),
            size: (world * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(format!("local packet producer validation: {e}"));
        }
        let vertex_groups = placements
            .iter()
            .map(|p| u(ranges[p.source].vertices).div_ceil(64))
            .max()
            .unwrap();
        let face_groups = placements
            .iter()
            .map(|p| u(ranges[p.source].faces).div_ceil(64))
            .max()
            .unwrap();
        Ok(Self {
            _sources: sources,
            ranges,
            placements,
            _world_offsets: offsets,
            local_vertices,
            local_faces,
            instances,
            transformed,
            vertex_pipeline,
            face_pipeline,
            vertex_groups,
            face_groups,
            raster_count,
            source_upload_bytes: vertex_bytes.len() + face_bytes.len(),
            descriptor_upload_bytes: descriptors.len(),
        })
    }
    pub(crate) fn matches_plan(&self, plan: &Plan, raster_count: usize) -> bool {
        self.raster_count == raster_count
            && self._sources.len() == plan.sources.len()
            && self
                ._sources
                .iter()
                .zip(&plan.sources)
                .all(|(a, b)| a.same(b))
            && self.placements.len() == plan.placements.len()
            && self
                .placements
                .iter()
                .zip(&plan.placements)
                .all(|(a, b)| a.source == b.source && a.raster_start == b.raster_start)
    }
    pub(crate) fn update_plan(
        &mut self,
        ctx: &af::gpu_context::GpuContext,
        plan: &Plan,
    ) -> Result<usize, String> {
        if !self.matches_plan(plan, self.raster_count) {
            return Err("changed local source/placement requires new producer".into());
        }
        let mut bytes = 0;
        for (index, p) in plan.placements.iter().enumerate() {
            // Compare exact bits (including signed zero), not approximate
            // float values or document-global revision.
            if matrix_bytes(self.placements[index]) != matrix_bytes(*p) {
                bytes += self.update_affine(ctx, index, p.rows, p.cofactors)?;
            }
        }
        Ok(bytes)
    }

    // Only update the 96-byte transform/normal matrices. The remaining
    // source offsets/raster range metadata, immutable vertex/index/normal
    // storage and other instances are unchanged.
    pub fn update_affine(
        &mut self,
        ctx: &af::gpu_context::GpuContext,
        index: usize,
        rows: [[f32; 4]; 3],
        cofactors: [[f32; 4]; 3],
    ) -> Result<usize, String> {
        let old = *self
            .placements
            .get(index)
            .ok_or("invalid placement index")?;
        let changed = Placement {
            rows,
            cofactors,
            ..old
        };
        // Near-plane/inverse/rigid admission is independently rechecked by
        // caller on every pose. This validates matrix byte integrity here.
        if !finite(changed) {
            return Err("nonfinite transform update".into());
        }
        ctx.queue.write_buffer(
            &self.instances,
            index as u64 * DESCRIPTOR_BYTES,
            &matrix_bytes(changed),
        );
        self.placements[index] = changed;
        self.descriptor_upload_bytes += MATRIX_BYTES as usize;
        Ok(MATRIX_BYTES as usize)
    }
    // Actual next consumer: the existing project_scene_packets shader reads
    // these world xyz slots and computes screen/bounds, then ordered bins
    // and scene.wgsl raster. No readback, no shader replacement.
    pub fn encode(
        &self,
        ctx: &af::gpu_context::GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        records: &wgpu::Buffer,
        triangle_start: usize,
        triangle_count: usize,
    ) -> Result<(), String> {
        if triangle_count != self.raster_count
            || triangle_start < 8
            || triangle_start
                .checked_add(self.raster_count.checked_mul(RECORD_WORDS).and_then(|v|v.checked_add(4)).ok_or("local raster packet size overflow")?)
                .and_then(|v| v.checked_mul(4))
                .is_none_or(|n| n as u64 > records.size())
        {
            return Err("local producer target does not match validated raster packet".into());
        }
        if self.ranges.is_empty() {
            return Err("local producer missing immutable source data".into());
        }
        let vertex_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Indexed local source transform"),
            layout: &self.vertex_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.local_vertices.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.instances.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.transformed.as_entire_binding(),
                },
            ],
        });
        let face_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Gather world vertices into qualified compact raster slots"),
            layout: &self.face_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.local_faces.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.instances.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.transformed.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: records.as_entire_binding(),
                },
            ],
        });
        for (label, pipeline, group, count) in [
            (
                "3d/transform local indexed vertices",
                &self.vertex_pipeline,
                &vertex_group,
                self.vertex_groups,
            ),
            (
                "3d/gather local indexed raster faces",
                &self.face_pipeline,
                &face_group,
                self.face_groups,
            ),
        ] {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(count, u(self.placements.len()), 1);
        }
        Ok(())
    }
}


#[cfg(test)]
#[test]
fn local_preview_experiment_default_and_explicit_scope_restore(){
    assert!(active()&&!explicit_diagnostic());
    diagnostic(false,||{
        assert!(!active()&&explicit_diagnostic());
        diagnostic(true,||assert!(active()&&explicit_diagnostic()));
        assert!(!active()&&explicit_diagnostic());
    });
    assert!(active()&&!explicit_diagnostic());
}
// Used for freshly built and reused mesh occurrence ranges.
// Caller must already have passed the same eligibility, geometry identity,
// full-face coverage, projected error, material and order checks as scene3d.
// prior_world is a borrowed renderer admission oracle. Never build a second
// transformed mesh for MoGraph.
pub(crate) fn add_mograph_placement(
    plan: &mut Plan,
    source: &Source,
    placement: &crate::mograph3d::Placement,
    range: std::ops::Range<usize>,
    prior_world: &[[f64; 3]],
) -> Result<(), String> {
    if placement.opacity != 1. || range.len() != source.geometry.1.len() || range.is_empty() {
        return Err("MoGraph placement needs opaque full-face admission".into());
    }
    let origin = std::array::from_fn(|i| placement.world[i * 4 + 3]);
    let basis = std::array::from_fn(|j| std::array::from_fn(|i| placement.world[i * 4 + j]));
    let (rows, cofactors) = qualified_affine(origin, basis, &source.geometry, prior_world)
        .ok_or_else(|| "MoGraph placement did not pass affine precision admission".to_owned())?;
    if rows != placement.rows || cofactors != placement.cofactors {
        return Err("MoGraph placement basis changed".into());
    }
    plan.add(source, range, rows, cofactors)
}

#[cfg(test)]
#[test]
fn mograph_borrows_one_source_and_refuses_bad_admission() {
    let source = Source {
        geometry: Arc::new((
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            vec![[0, 1, 2]],
        )),
        imported_normals: None,
    };
    let mut plan = Plan::default();
    for i in 0..2 {
        let x = i as f64 * 4.;
        let mut p = crate::mograph3d::Placement {
            identity: format!("cell-{i}"),
            ordinal:i,
            world: [
                1., 0., 0., x, 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ],
            rows: [[1., 0., 0., x as f32], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            cofactors: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            opacity: 1.,
            source_delay:None,
            mirrored: false,
        };
        let world = [[x, 0., 0.], [x + 1., 0., 0.], [x, 1., 0.]];
        assert!(add_mograph_placement(&mut plan, &source, &p, i..i + 1, &[[100.; 3]; 3]).is_err());
        assert!(add_mograph_placement(&mut plan, &source, &p, i..i + 2, &world).is_err());
        p.opacity = 0.5;
        assert!(add_mograph_placement(&mut plan, &source, &p, i..i + 1, &world).is_err());
        p.opacity = 1.;
        add_mograph_placement(&mut plan, &source, &p, i..i + 1, &world).unwrap();
        assert_eq!(plan.placements[i].raster_start, i);
        assert_eq!(plan.placements[i].source, 0);
    }
    assert_eq!(plan.placements.len(), 2);
    assert_eq!(plan.sources.len(), 1);
    assert!(plan.sources[0].same(&source));
}

#[cfg(any(test,afs_wide_visible_qualification))]
#[cfg_attr(test,test)]
pub fn expanded_local_preflight_preserves_full_width_source_and_checked_limits(){
    let source=Source{geometry:Arc::new((vec![[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],vec![[0usize,1,2];105_800])),imported_normals:None};
    let rows=[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.]];
    let p=Placement{source:0,raster_start:0,rows,cofactors:rows};
    let mut limits=wgpu::Limits::default();
    assert!(preflight_local_plan(std::slice::from_ref(&source),&[p],105_800,&limits).is_ok());
    limits.max_storage_buffer_binding_size=1024;
    assert!(preflight_local_plan(std::slice::from_ref(&source),&[p],105_800,&limits).is_err());
    limits.max_storage_buffer_binding_size=128*1024*1024;
    limits.max_compute_workgroups_per_dimension=1;
    assert!(preflight_local_plan(std::slice::from_ref(&source),&[p],105_800,&limits).is_err());
    limits.max_compute_workgroups_per_dimension=65535;
    assert!(preflight_local_plan(std::slice::from_ref(&source),&[p,p],131_072,&limits).is_err());
    assert!(preflight_local_plan(std::slice::from_ref(&source),&[p],131_073,&limits).is_err());
}
