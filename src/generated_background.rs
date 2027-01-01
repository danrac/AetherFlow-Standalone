//! Explicit generated-background coverage. A workflow source is centered at its
//! *unscaled* bounds by editor::instance; the node offset and source-local
//! anchor must move together before scaling. Never change other node defaults.
use crate::{
    document::{Document, Transform},
    workflows as wf,
};

/// Uniform axis-aligned cover, preserving aspect ratio and placing the source
/// center at the canvas center. This is an explicit placement operation, not a
/// generation receipt or a change to the default workflow instance.
pub fn cover_instance(
    source: [f64; 2],
    canvas: [u32; 2],
    opacity: f64,
) -> Result<wf::Instance, String> {
    if source.iter().any(|v| !v.is_finite() || *v <= 0.)
        || canvas.contains(&0)
        || !opacity.is_finite()
        || !(0. ..=1.).contains(&opacity)
    {
        return Err("Invalid source/canvas extent or instance opacity".into());
    }
    let scale = (f64::from(canvas[0]) / source[0]).max(f64::from(canvas[1]) / source[1]);
    if !scale.is_finite() || scale <= 0. {
        return Err("Invalid background cover scale".into());
    }
    let center = [source[0] / 2., source[1] / 2.];
    Ok(wf::Instance {
        offset: center,
        transform: Transform {
            anchor: center,
            rotation: 0.,
            scale: [scale; 2],
        },
        opacity,
    })
}

/// Fit an existing, selected version of a generated image to the specified
/// native target composition. Retain the node, asset, generation versions and
/// timeline bridge identities. Reject incompatible shared direct targets rather
/// than silently changing the framing of another composition.
pub fn fit_generated_background(
    doc: &Document,
    workflow_id: &str,
    node_id: &str,
    target_composition: &str,
) -> Result<Document, String> {
    let target = doc
        .compositions
        .iter()
        .find(|c| c.id == target_composition)
        .ok_or("Background target composition is missing")?;
    let canvas = [target.width, target.height];
    let mut book = wf::read(doc)?;
    let workflow = book
        .workflows
        .iter_mut()
        .find(|w| w.id == workflow_id)
        .ok_or("Background workflow is missing")?;
    let node = workflow
        .nodes
        .iter_mut()
        .find(|n| n.id == node_id && n.kind == "image_generate")
        .ok_or("Choose an Image Generator node")?;
    let selected = node
        .item
        .as_ref()
        .filter(|id| {
            node.generation
                .as_ref()
                .is_some_and(|s| s.versions.iter().any(|v| &v.asset == *id))
        })
        .ok_or("Choose a real saved generated image version first")?;
    let asset = doc
        .assets
        .iter()
        .find(|a| &a.id == selected && a.kind == "image")
        .ok_or("Selected generated image asset is missing")?;
    for bridge in wf::timeline_bridges(doc)?
        .bridges
        .iter()
        .filter(|b| b.workflow_id == workflow_id && b.source_node == node_id)
    {
        let other = doc
            .compositions
            .iter()
            .find(|c| c.id == bridge.target_composition)
            .ok_or("Missing connected background target")?;
        if [other.width, other.height] != canvas {
            return Err("Generated node is shared by differently sized timeline canvases; use a separate node or placement branch".into());
        }
    }
    node.instance = cover_instance(asset.size, canvas, node.instance.opacity)?;
    let mut next = doc.clone();
    // Normal store recompiles connected bridge sources and preserves stable
    // timeline/child identities. Selection and generation receipts are untouched.
    wf::store(&mut next, &book)?;
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Time, editor, export, generation, render, storage};
    use std::{
        path::{Path, PathBuf},
        sync::atomic::AtomicBool,
    };
    fn native_frame(doc: &Document, comp: &str) -> crate::gpu_frame::GpuFrame {
        let mut d = doc.clone();
        d.active_composition = Some(comp.to_owned());
        render::at_time_gpu_cancelable(&d, Time::new(0, 1).unwrap(), &|| false)
            .expect("native GPU render")
    }
    fn portable(root: &Path) -> Document {
        let mut doc = editor::blank();
        doc.composition_mut().width = 320;
        doc.composition_mut().height = 180;
        let target_id = doc.composition().id.clone();
        let mut w = wf::new_workflow("background-fit", "Generated background fit");
        w.width = 320;
        w.height = 180;
        let mut generator = wf::new_node(&w, "image_generate");
        generator.generation.as_mut().unwrap().image_workflow =
            Some(generation::ImageWorkflow::Flux2Klein);
        generator.instance.transform.scale = [320. / 96.; 2]; // old incorrect scaled top-left
        w.nodes.push(generator);
        let mut target = wf::new_node(&w, "composition");
        wf::bind(&doc, &mut target, &target_id).unwrap();
        w.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        let png = root.join("fixture.png");
        image::ImageBuffer::from_fn(96, 54, |x, y| {
            image::Rgba([100u8 + x as u8, 20 + y as u8, 30, 255])
        })
        .save(&png)
        .unwrap();
        let doc = generation::accept(
            &doc,
            "background-fit",
            "node-1",
            &png,
            &root.join("Media"),
            "test-fixture",
        )
        .unwrap();
        wf::connect_timeline_input(&doc, "background-fit", "node-2", 0, "node-1", "Image").unwrap()
    }
    #[test]
    fn generated_background_cover_center_and_crop() {
        let fit = cover_instance([100., 100.], [320, 180], 0.8).unwrap();
        assert_eq!(fit.offset, [50., 50.]);
        assert_eq!(fit.transform.anchor, [50., 50.]);
        assert_eq!(fit.transform.scale, [3.2, 3.2]);
        assert_eq!(fit.opacity, 0.8);
        // Scaled source is centered, extends past the top/bottom, no stretch.
        assert_eq!(
            cover_instance([768., 432.], [1280, 720], 1.)
                .unwrap()
                .transform
                .scale,
            [5. / 3.; 2]
        );
    }
    #[test]
    fn generated_background_cover_gpu_retains_real_version_and_bridge() {
        let directory = std::env::temp_dir().join(format!(
            "afs-generated-background-cover-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let fixture = std::env::var_os("AFS_GENERATED_BACKGROUND_FIXTURE").map(PathBuf::from);
        let doc = fixture
            .as_ref()
            .map(|path| storage::open(path).unwrap())
            .unwrap_or_else(|| portable(&directory));
        let bridge = wf::timeline_bridges(&doc)
            .unwrap()
            .bridges
            .first()
            .unwrap()
            .clone();
        let old = wf::read(&doc).unwrap();
        let selected = old
            .workflows
            .iter()
            .find(|w| w.id == bridge.workflow_id)
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.id == bridge.source_node)
            .unwrap()
            .clone();
        let before = native_frame(&doc, &bridge.generated_composition);
        let before_pixels = before.readback_image().unwrap();
        assert!(
            before_pixels.pixels[0][3] < 0.01,
            "old top-left inset reproduced"
        );
        let fixed = fit_generated_background(
            &doc,
            &bridge.workflow_id,
            &bridge.source_node,
            &bridge.target_composition,
        )
        .unwrap();
        let after_bridge = wf::timeline_bridges(&fixed)
            .unwrap()
            .bridges
            .first()
            .unwrap()
            .clone();
        assert_eq!(bridge.connection_id, after_bridge.connection_id);
        assert_eq!(bridge.layer_id, after_bridge.layer_id);
        assert_eq!(bridge.child_layers, after_bridge.child_layers);
        assert_eq!(
            bridge.generated_composition,
            after_bridge.generated_composition
        );
        assert_eq!(fixed.assets, doc.assets);
        let target = |d: &Document| {
            d.compositions
                .iter()
                .find(|c| c.id == bridge.target_composition)
                .unwrap()
                .clone()
        };
        assert_eq!(
            target(&fixed),
            target(&doc),
            "existing parent composition and all authored layers unchanged"
        );
        let current = wf::read(&fixed).unwrap();
        let node = current
            .workflows
            .iter()
            .find(|w| w.id == bridge.workflow_id)
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.id == bridge.source_node)
            .unwrap();
        assert_eq!(node.item, selected.item);
        assert_eq!(node.generation, selected.generation);
        let after = native_frame(&fixed, &bridge.generated_composition);
        let pixels = after.readback_image().unwrap();
        let w = pixels.width as usize;
        let h = pixels.height as usize;
        // Scan every edge, not only four corners; cover may crop for different aspect ratios.
        for y in 0..h {
            for x in [0, w - 1] {
                assert!(
                    pixels.pixels[y * w + x][3] > 0.99,
                    "uncovered vertical edge {x},{y}"
                );
            }
        }
        for x in 0..w {
            for y in [0, h - 1] {
                assert!(
                    pixels.pixels[y * w + x][3] > 0.99,
                    "uncovered horizontal edge {x},{y}"
                );
            }
        }
        assert_eq!(
            fit_generated_background(
                &fixed,
                &bridge.workflow_id,
                &bridge.source_node,
                &bridge.target_composition
            )
            .unwrap(),
            fixed
        );
        let project = directory.join("Visual Art - Full Bleed.afp");
        storage::atomic_write(
            &project,
            &storage::project_bytes(&fixed, &project).unwrap(),
            storage::Fault::None,
        )
        .unwrap();
        let opened = storage::open(&project).unwrap();
        assert_eq!(
            pixels.pixels,
            native_frame(&opened, &bridge.generated_composition)
                .readback_image()
                .unwrap()
                .pixels
        );
        let cancel = AtomicBool::new(false);
        for (name, gpu) in [
            ("before-background.png", before),
            ("after-background.png", after),
            (
                "before-composition.png",
                native_frame(&doc, &bridge.target_composition),
            ),
            (
                "after-composition.png",
                native_frame(&fixed, &bridge.target_composition),
            ),
        ] {
            std::fs::write(
                directory.join(name),
                export::gpu_image_bytes(&gpu, export::ImageFormat::Png8, None, &cancel).unwrap(),
            )
            .unwrap();
        }
        println!("Full-bleed verified artifacts: {}", directory.display());
    }
}
