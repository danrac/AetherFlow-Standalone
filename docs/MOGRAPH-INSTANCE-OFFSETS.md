# Instance offset axes and scale
The existing MoGraph mesh Transform and Randomize nodes expose World and
Local Offset axes (per-instance mode). World is the existing behavior and
the default in all older projects. Local translates and rotates using the
current placement's orthonormal frame: after aligned Surface distribution,
X/Y are tangent-plane axes and Z is the outward normal. Z rotation is roll;
X/Y rotation deliberately tilts the instance. Translation is measured in
unscaled units, not multiplied by previous instance size.

Transform includes existing uniform Scale plus Scale X/Y/Z factors (1 is
neutral). Randomize includes independent bounded Scale X/Y/Z variation
(0–0.99 fraction, so every scale remains positive). All use existing
keyframes, field weight and per-candidate seeded IDs. Axis scale uses the
current instance basis, followed by the authored offset rotation; chosen
World/Local changes rotation and translation coordinates only. Whole Group
retains per-instance settings dormant and continues using its historical
world behavior. Local/axis operations refuse singular or sheared placement
frames rather than fabricating a tangent. The source mesh and guide remain
unchanged; authored modifier parameters persist in saved projects.
