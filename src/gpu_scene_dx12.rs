//! DX12-only depth ordering for the mesh scene. Keep Metal's shader bytes intact.
use super::fail;
use crate::Result;

const DEPTH: &str = "let legacy_z = a*s0.z+b*s1.z+c*s2.z;";
const ORDER: &str = "let legacy_z = a*s0.z+b*s1.z+c*s2.z;
        let base_z = min(s0.z, min(s1.z, s2.z));
        let delta_z = vec3<f32>(s0.z,s1.z,s2.z) - vec3<f32>(base_z);
        let order_z = base_z + dot(vec3<f32>(a,b,c), delta_z);";

/// At a projected edge, two surfaces can differ by just one f32 ULP.
/// Interpolate offsets from the least reciprocal depth so that rounding the
/// three products does not lose the shared leading bits before comparison.
/// Use dot so optimized DXC keeps the offset reduction together.
/// Keep the original denominator paired with its perspective numerators.
pub(super) fn depth_ordering(source: &str) -> Result<String> {
    let mut out = source.to_owned();
    for (from, to) in [
        (DEPTH, ORDER),
        ("if legacy_z > depth", "if order_z > depth"),
        ("if legacy_z <= depth", "if order_z <= depth"),
        (
            "if legacy_z <= receiver_depth",
            "if order_z <= receiver_depth",
        ),
        (" depth=legacy_z;", " depth=order_z;"),
        ("receiver_depth=legacy_z;", "receiver_depth=order_z;"),
        ("depth = legacy_z;", "depth = order_z;"),
    ] {
        if out.matches(from).count() != 1 {
            return Err(fail(format!("DX12 scene depth anchor changed: {from}")));
        }
        out = out.replacen(from, to, 1);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::{
        bounded_scene_shader_source_full_variant, empty_ray_scene_shader,
        scene_shader_source_variant,
    };
    use super::*;
    use wgpu::naga::{front::wgsl, valid};

    #[test]
    fn depth_variants_keep_perspective_denominators() {
        for optical in [false, true] {
            for residual in [false, true] {
                let stock = scene_shader_source_variant(optical, residual);
                let bounded = bounded_scene_shader_source_full_variant(optical, residual).unwrap();
                for input in [stock, bounded.as_str()] {
                    for source in [
                        input.to_owned(),
                        empty_ray_scene_shader(input.to_owned()).unwrap(),
                    ] {
                        let rewritten = depth_ordering(&source).unwrap();
                        assert_eq!(rewritten.matches("order_z").count(), 7);
                        assert_eq!(
                            rewritten.matches("/legacy_z").count(),
                            source.matches("/legacy_z").count()
                        );
                        assert!(rewritten
                            .contains("let point = (a*s0.z*w0+b*s1.z*w1+c*s2.z*w2)/legacy_z;"));
                        let module = wgsl::parse_str(&rewritten).unwrap();
                        valid::Validator::new(
                            valid::ValidationFlags::all(),
                            valid::Capabilities::all(),
                        )
                        .validate(&module)
                        .unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn depth_rewrite_rejects_missing_and_duplicate_anchors() {
        let source = scene_shader_source_variant(false, false);
        for anchor in [DEPTH, "if legacy_z <= receiver_depth", "depth = legacy_z;"] {
            assert!(depth_ordering(&source.replace(anchor, "")).is_err());
            assert!(depth_ordering(&format!("{source}\n{anchor}")).is_err());
        }
    }
}
