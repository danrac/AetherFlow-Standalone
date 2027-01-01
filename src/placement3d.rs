//! Deterministic, bounded placement for native static box geometry, not a physics engine.
use crate::{
    document::{Document, Layer, Time},
    error, Result,
};

type Bounds = [[f64; 2]; 3];
type Interval = [f64; 2];
const MAX_BOXES: usize = 32;
const WORLD_LIMIT: f64 = 1e6;
const CLEARANCE_MAX: f64 = 100_000.;

fn invalid() -> crate::Error {
    error(
        "UNSUPPORTED_GEOMETRY",
        "layer",
        "Placement needs static unparented native cube boxes without displacement",
    )
}
fn no_fit() -> crate::Error {
    error(
        "PLACEMENT_NO_FIT",
        "keepClearXZ",
        "No safe position on this support surface",
    )
}
fn direct_parent(doc: &Document, layer: &Layer) -> Option<String> {
    crate::parenting3d::link(doc, &layer.id)
        .and_then(|l| l.parent)
        .or_else(|| crate::parenting::link(doc, &layer.id).and_then(|l| l.parent))
}
fn extent(doc: &Document, layer: &Layer, axial: bool) -> Result<Bounds> {
    let object = layer.object_transform.as_ref().ok_or_else(invalid)?;
    let item = layer
        .source
        .as_ref()
        .and_then(|source| doc.assets.iter().find(|a| &a.id == source));
    if !layer.scene_3d
        || !layer.spatial_coordinates
        || !layer.visible
        || layer.opacity <= 0.
        || !layer.tracks.is_empty()
        || !layer.expressions.is_empty()
        || !layer.modifiers.is_empty()
        || layer.timing.is_some()
        || !layer.effects.is_empty()
        || !layer.masks.is_empty()
        || layer.matte.is_some()
        || crate::parenting3d::link(doc, &layer.id).is_some()
        || crate::parenting::link(doc, &layer.id).is_some()
        || crate::modifiers::render_matrix(doc, layer) != crate::modifiers::IDENTITY3
        || object.anchor != [0.; 3]
        || (axial && object.rotation != [0.; 3])
        || item
            .and_then(|a| a.primitive.as_ref())
            .is_none_or(|p| p.kind != "cube")
        || crate::lighting::surface(doc, &layer.id)
            .is_some_and(|s| s.maps.has_height_displacement())
    {
        return Err(invalid());
    }
    let (vertices, _, _) = crate::scene3d::selection_geometry(doc, layer, Time { num: 0, den: 1 })?;
    if vertices.len() != 8 || vertices.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid());
    }
    let mut extent = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for v in vertices {
        for i in 0..3 {
            extent[i][0] = extent[i][0].min(v[i]);
            extent[i][1] = extent[i][1].max(v[i]);
        }
    }
    if extent
        .iter()
        .any(|[a, b]| (b - a) <= 1e-8 || a.abs() > WORLD_LIMIT || b.abs() > WORLD_LIMIT)
    {
        return Err(invalid());
    }
    Ok(extent)
}
fn overlap(a: Interval, b: Interval) -> bool {
    a[0] < b[1] && b[0] < a[1]
}
fn shifted(interval: Interval, delta: f64) -> Interval {
    [interval[0] + delta, interval[1] + delta]
}
fn solve(
    cur: [f64; 3],
    a: Bounds,
    support: Bounds,
    clear: [Interval; 2],
    clearance: f64,
    others: &[Bounds],
) -> Option<[f64; 3]> {
    let x = [
        support[0][0] + (cur[0] - a[0][0]),
        support[0][1] - (a[0][1] - cur[0]),
    ];
    let z = [
        support[2][0] + (cur[2] - a[2][0]),
        support[2][1] - (a[2][1] - cur[2]),
    ];
    if x[0] > x[1] || z[0] > z[1] {
        return None;
    }
    let y = support[1][0] - (a[1][1] - cur[1]);
    // Construct the touching support endpoint directly; numerical error in
    // subtracting/translating must not create a phantom vertical blocker.
    let ybox = [support[1][0] - (a[1][1] - a[1][0]), support[1][0]];
    let mut xs = vec![x[0], x[1], cur[0].clamp(x[0], x[1])];
    let mut zs = vec![z[0], z[1], cur[2].clamp(z[0], z[1])];
    let mut blocked = vec![];
    let mut add = |rectangle: [Interval; 2], margin: f64| {
        let expanded = [0, 2].map(|i| {
            let axis = rectangle[i / 2];
            [
                axis[0] - (a[i][1] - cur[i]) - margin,
                axis[1] + (cur[i] - a[i][0]) + margin,
            ]
        });
        xs.extend(expanded[0]);
        zs.extend(expanded[1]);
        blocked.push(expanded);
    };
    add(clear, clearance);
    for box_ in others.iter().filter(|b| overlap(ybox, b[1])) {
        add([box_[0], box_[2]], 0.);
    }
    let mut best: Option<(f64, f64, f64)> = None;
    for &p in &xs {
        for &q in &zs {
            if p < x[0]
                || p > x[1]
                || q < z[0]
                || q > z[1]
                || blocked
                    .iter()
                    .any(|b| b[0][0] < p && p < b[0][1] && b[1][0] < q && q < b[1][1])
                || [p, y, q].iter().any(|v| v.abs() > WORLD_LIMIT)
            {
                continue;
            }
            let option = ((p - cur[0]).powi(2) + (q - cur[2]).powi(2), p, q);
            if best.is_none_or(|v| option < v) {
                best = Some(option);
            }
        }
    }
    best.map(|(_, x, z)| [x, y, z])
}

pub(crate) fn position(
    doc: &mut Document,
    layer: &str,
    support: &str,
    zone: [Interval; 2],
    clearance: f64,
) -> Result<()> {
    if !clearance.is_finite()
        || !(0. ..=CLEARANCE_MAX).contains(&clearance)
        || zone.iter().any(|[lo, hi]| {
            !lo.is_finite()
                || !hi.is_finite()
                || lo >= hi
                || lo.abs() > WORLD_LIMIT
                || hi.abs() > WORLD_LIMIT
        })
    {
        return Err(error(
            "INVALID_VALUE",
            "keepClearXZ",
            "Use two finite increasing world intervals and bounded nonnegative clearance",
        ));
    }
    if layer == support {
        return Err(error(
            "INVALID_REFERENCE",
            "support",
            "Support must be an independent box",
        ));
    }
    let c = doc.composition();
    let find = |id: &str, path: &str| {
        c.layers.iter().find(|l| l.id == id).ok_or_else(|| {
            error(
                "MISSING_OBJECT",
                path,
                "Layer not found in this composition",
            )
        })
    };
    let i = find(layer, "layer")?;
    let floor = extent(doc, find(support, "support")?, true)?;
    let a = extent(doc, i, true)?;
    if c.layers
        .iter()
        .any(|other| direct_parent(doc, other).as_deref() == Some(layer))
    {
        return Err(invalid());
    }
    let mut blockers = vec![];
    for l in c.layers.iter().filter(|l| {
        l.id != layer
            && l.id != support
            && l.scene_3d
            && l.camera.is_none()
            && l.light.is_none()
            && l.kind != "null"
            && l.visible
    }) {
        if blockers.len() >= MAX_BOXES - 2 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "layer",
                "At most 32 visible 3D boxes for placement",
            ));
        }
        // A rotated static cube may block space conservatively by its full
        // world AABB; a mover or support must remain axis aligned.
        blockers.push(extent(doc, l, false)?);
    }
    let original = i.object_transform.as_ref().unwrap().position;
    let new = solve(original, a, floor, zone, clearance, &blockers).ok_or_else(no_fit)?;
    let delta = [0, 1, 2].map(|n| new[n] - original[n]);
    let candidate = [0, 1, 2].map(|n| shifted(a[n], delta[n]));
    let guard = zone.map(|[lo, hi]| [lo - clearance, hi + clearance]);
    // Boundary candidates intentionally touch the requested clearance or a
    // support edge. Allow only sub-millionth-pixel arithmetic noise in the
    // independent translated/AABB check; the search uses open exact bounds.
    const ROUND_OFF: f64 = 1e-8;
    let penetrates = |a: Interval, b: Interval| a[0] < b[1] - ROUND_OFF && b[0] < a[1] - ROUND_OFF;
    if [0, 2].into_iter().any(|i| {
        candidate[i][0] < floor[i][0] - ROUND_OFF || candidate[i][1] > floor[i][1] + ROUND_OFF
    }) || (candidate[1][1] - floor[1][0]).abs() > ROUND_OFF
        || (penetrates(candidate[0], guard[0]) && penetrates(candidate[2], guard[1]))
        || blockers
            .iter()
            .any(|b| (0..3).all(|i| penetrates(candidate[i], b[i])))
    {
        return Err(no_fit());
    }
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .position = new;
    Ok(())
}
