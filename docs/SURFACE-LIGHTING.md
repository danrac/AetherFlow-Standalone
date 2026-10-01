# Mesh materials and scene lighting

This page records the first material baseline. Current additions: [scene light layers and hard shadows](SCENE-LIGHTS.md), [mesh textures](GPU-MESH-TEXTURES.md), and [texture filtering](TEXTURE-FILTERING.md). The limitations below describe the original increment, not all current functionality.

Select a mesh layer and open Properties → Material & Scene Lighting. Enable **Use authored material** to replace the legacy violet surface. Material color is linear RGB; roughness and specular are 0–1, emission is an additive color multiplier. Direction X/Y/Z points from the surface toward the directional light in composition world coordinates. Light color, intensity and ambient are shared by authored materials in the active composition.

This first implementation is a two-sided, flat-normal diffuse/Blinn-Phong with per-pixel highlights surface shader. It renders through the existing mesh compositor, including normal viewer and export evaluation. It is not a physically based material estimator. It currently has one directional light plus ambient illumination, no cast shadows, texture maps, normal maps, point/spot light objects, or parameter animation. The controls are only shown for mesh layers; ordinary 3D image planes retain their existing unlit rendering.

Existing projects preserve their legacy appearance until the material is enabled. Authored settings use versioned `org.aetherflow.surface-lighting` data with the `surface-lighting.v1` required feature. Document validation bounds the settings. Save/reopen and normal Undo/Redo retain them; layer duplication copies the material, and normal document commands prune deleted object associations.

Tests in `tests/lighting.rs` check independently known diffuse values, finite degenerate vectors and roughness extremes, actual mesh render changes, save/reopen, Undo, and duplicate material preservation. See `out/prototype/validate-lighting-final.log` and `out/prototype/gpu-lighting.log` for current regression results. Native mouse-based acceptance is NOT RUN while the Mac is locked.

Next integration: typed shader nodes with material inputs and explicit geometry consumers, additional lights and environment sampling, followed by managed optional model workflows. No model generation or runtime downloads are added in this stage.

Open `Examples/mesh-materials.afp` in the packaged build for a two-material cube scene. Reproduce it with `python3 examples/generate_materials.py`.
