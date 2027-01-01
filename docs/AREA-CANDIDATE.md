# Rectangular light candidate

Requires area-light.v1 and kind area. Width and height are world distances from 1 to 10,000 with default 200. Key lightAreaWidth and lightAreaHeight and the existing position, rotation, color and intensity properties. Rotation sets the local XY frame and the emitting normal points along local −Z. Neither object scale nor point reference distance controls area. Switching type requires clearing incompatible animation keys.

Intensity scales emitted radiance per unit area. Midpoint quadrature on a 1×1, 2×2, 3×3 or 4×4 grid integrates the native material response times projected emitter area over squared distance, with a separate finite visibility query per sample. Shadow spread is disabled for this type. The emitter itself is invisible. Direct shading and secondary-hit shading share the sampled response. Shadow catchers normalize blocked projected solid angle. Particles and volume lighting reject this type.

transportSamples is independent in Preview and Final, default four. Adaptive work copies cap at one and four. Slot tag 3 uses the existing Spotlight table, containing full rotated width and height vectors and sample count. No change to header length, triangle stride or ray stride. The pre-triangle table must be freshly uploaded on resident paths.

Apple M4 Metal admission passed on the standalone Area checkpoint. The combined material candidate also exercised dense shadows, mirror and glass panels, UI movement, inspector edits, Undo, reopen, unsupported atmospherics and Review24 pixel parity. The 2×2 grid produces visible discrete shadow edges and the 4×4 grid can still show them. Near-field convergence, mixed emitter stress, combined instancing and live app acceptance remain open.
