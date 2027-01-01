//! DXC inlines each WGSL call. Keep the packet ABI but move the vector load
//! outside its field switch and omit branches excluded by the actual packet.
use super::TriangleView;
#[cfg(any(windows, test))]
use super::{empty_ray_scene_shader, fail};
use crate::ray_scene::ReflectionTriangle;
#[cfg(any(windows, test))]
use crate::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rays {
    geometry: bool,
    primary_images: bool,
    diffuse: bool,
    specular: bool,
    glass: bool,
    scatter: bool,
    texture: bool,
    multihit: bool,
}

impl Rays {
    pub(super) fn classify(triangles: TriangleView<'_>, rays: &[ReflectionTriangle]) -> Self {
        let mut key = Self::default();
        if !cfg!(windows) {
            return key;
        }
        key.geometry = !rays.is_empty();
        for t in triangles.iter() {
            let p = &t.packet;
            key.primary_images |=
                p[18][3] > 0. || p[58][3] > 0. || p[60][3] > 0. || p[61][1] != 0. || p[63][3] != 0.;
            if !key.geometry {
                if key.primary_images {
                    break;
                }
                continue;
            }
            key.diffuse |= p[55][3] > 0.;
            key.multihit |= p[56][3] > 1.;
            key.specular |= p[23][3] > 0.;
            key.glass |= p[69][3] > 0. && p[71][1] > 0.;
            key.scatter |= p[48][3] >= 65536.;
        }
        for ray in rays {
            key.texture |= ray.texture_info[3] > 0.;
            key.scatter |= ray.dielectric_id >= 65536;
        }
        key
    }

    #[cfg(any(windows, test))]
    pub(super) fn shader(self, mut s: String) -> Result<String> {
        // These three branches each inline the trilinear atlas sampler
        // several times. Keep vertex displacement, environment sampling,
        // unlit overlays, shadow casters and procedural fields independent.
        if !self.primary_images {
            splice(
                &mut s,
                "let normal_map=triangle_vector(base,60u);",
                "let refraction_normal=n;",
                "",
            )?;
            splice(
                &mut s,
                "let maps=triangle_vector(base,58u);\n            if tri&&",
                "var object_color=1.0;",
                "",
            )?;
            splice(
                &mut s,
                "let texture=triangle_vector(base,18u);\n            if tri {",
                "let receiver=u32(triangle_vector(base,57u).z);",
                "",
            )?;
        }
        if !self.geometry {
            s = empty_ray_scene_shader(s)?;
        } else {
            // No sample count, material value, visibility test or denoising
            // guide is modified. A preview and its crop use the same key.
            if !self.glass {
                splice(
                    &mut s,
                    "if transmission>0.0 && triangle_vector(base,71u).y>0.0 {",
                    "if transmission>0.0 && triangle_vector(base,71u).z==0.0 {",
                    "",
                )?;
            }
            if !self.scatter {
                splice(
                    &mut s,
                    "if medium_id>=65536u {\n",
                    "var rgb = color*(direction.w+params.z)",
                    "",
                )?;
                splice(
                    &mut s,
                    "if shell>=65536u {\n",
                    "let pbr=vector(hit,6u).z>0.0;",
                    "",
                )?;
            }
            if !self.texture {
                // Negative texture tags are procedural fields. Keep their
                // evaluation after the three positive-tag image branches.
                splice(
                    &mut s,
                    "\n    if tri {\n        let e0=p1-p0;",
                    "var field_roughness=vector(hit,9u).x;",
                    "\n    ",
                )?;
            }
            if self.diffuse {
                // Compute GI once per branch. Its residual is read only
                // when the denoiser requests it, as in the original shader.
                for expression in [
                    "indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count)",
                    "diffuse_albedo*indirect_diffuse(base,point,n,geometric_normal,bounce_count)",
                ] {
                    let body = format!("let gi={expression};gi_residual=gi;rgb+=gi;");
                    let original = format!(
                        "if triangle_vector(base,70u).z>1.5 {{\n                            {body}\n                        }}else{{rgb+={expression};}}"
                    );
                    if s.matches(&original).count() != 1 {
                        return Err(fail("unexpected GI accumulation in DX12 scene shader"));
                    }
                    s = s.replacen(&original, &body, 1);
                }
            } else {
                splice(
                    &mut s,
                    "if bounce_count>0u && triangle_vector(base,69u).w<1.0 {",
                    "let env=triangle_vector(base,57u);",
                    "",
                )?;
            }
            if !self.specular {
                splice(
                    &mut s,
                    "if reflection_samples>0u && triangle_vector(base,69u).w==0.0 {",
                    "var rough_light=vec3<f32>(0.0);",
                    "",
                )?;
            }
            // Only a nonzero diffuse depth above one allows a second
            // lit_vertex call, including on specular and dielectric paths.
            if !self.multihit {
                splice(
                    &mut s,
                    "let first=lit_vertex(base,origin,direction);",
                    "\n}\nfn scene_ray_radiance_origin(",
                    "return lit_vertex(base,origin,direction).radiance;",
                )?;
            }
        }
        compact_packet_reads(s)
    }
}

#[cfg(any(windows, test))]
fn splice(s: &mut String, start: &str, end: &str, replacement: &str) -> Result<()> {
    let err = || fail(format!("DX12 scene shader anchor changed: {start}"));
    let (prefix, rest) = s.split_once(start).ok_or_else(err)?;
    let (span, after) = rest.split_once(end).ok_or_else(err)?;
    if rest.contains(start) || after.contains(end) {
        return Err(err());
    }
    let i = prefix.len();
    s.replace_range(i..i + start.len() + span.len(), replacement);
    Ok(())
}

// In the original switch every arm calls vector(), which loads four
// storage words. DXC expands all 37 arms at every call site *before*
// folding literal indices. Compute the same word address, then load once.
// Read offsets from the source itself so the layout has just one owner.
#[cfg(any(windows, test))]
fn compact_packet_reads(mut s: String) -> Result<String> {
    const START: &str = "    switch index {\n        case 8u:";
    const END: &str = "        default: { return vec4<f32>(0.0); }";
    let start = s
        .find(START)
        .ok_or_else(|| fail("missing triangle packet switch"))?;
    let stop = s[start..]
        .find(END)
        .ok_or_else(|| fail("missing triangle packet default"))?
        + start;
    let mut out = String::from("    var address=0u;\n    switch index {\n");
    let mut count = 0;
    for arm in s[start..stop].lines().skip(1) {
        let err = || fail("unexpected triangle packet layout");
        let (case, args) = arm.split_once("return vector(").ok_or_else(err)?;
        let (base, index) = args
            .strip_suffix("); }")
            .and_then(|v| v.split_once(", "))
            .ok_or_else(err)?;
        if !matches!(base, "data[base]" | "base+4u") {
            return Err(err());
        }
        out.push_str(&format!("{case}address={base}+4u*{index}; }}\n"));
        count += 1;
    }
    if count != 37 || !s[stop..].starts_with(&format!("{END}\n    }}\n}}")) {
        return Err(fail("unexpected triangle packet switch extent"));
    }
    out.push_str(END);
    out.push_str("\n    }\n    return vector(address,0u);");
    s.replace_range(start..stop + END.len() + "\n    }".len(), &out);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::super::{bounded_scene_shader_source_full_variant, scene_shader_source_variant};
    use super::*;

    #[test]
    fn dx12_specialization_validates_all_scene_templates() {
        let all = Rays {
            geometry: true,
            primary_images: true,
            specular: true,
            diffuse: true,
            glass: true,
            scatter: true,
            texture: true,
            multihit: true,
        };
        let single = Rays {
            geometry: true,
            ..Default::default()
        };
        for (optical, residual) in [(false, false), (true, false), (false, true), (true, true)] {
            for input in [
                scene_shader_source_variant(optical, residual).to_owned(),
                bounded_scene_shader_source_full_variant(optical, residual).unwrap(),
            ] {
                for key in [
                    Rays::default(),
                    Rays {
                        primary_images: true,
                        ..Default::default()
                    },
                    all,
                    Rays {
                        specular: true,
                        ..single
                    },
                    Rays {
                        diffuse: true,
                        ..single
                    },
                    Rays {
                        texture: true,
                        scatter: true,
                        glass: true,
                        ..single
                    },
                ] {
                    let src = key.shader(input.clone()).unwrap();
                    assert_eq!(src.matches("return vector(address,0u);").count(), 1);
                    assert!(src.contains("if texture.w<0.0 {"));
                    let m = wgpu::naga::front::wgsl::parse_str(&src).unwrap();
                    use wgpu::naga::valid::*;
                    Validator::new(ValidationFlags::all(), Capabilities::all())
                        .validate(&m)
                        .unwrap();
                }
            }
        }
    }
}
