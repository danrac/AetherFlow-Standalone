# Native Motion Math

Animation library: **Motion Value**, **Motion Vector**, **Motion Math**.
Motion Value is a single finite authored number. Motion Vector combines
three independent X/Y/Z scalar Motion inputs; each disconnected input has
a numeric default. Motion Math uses ordered A and B inputs and Add,
Subtract, Multiply or Divide. Each input accepts scalar or XYZ vector
signals, with editable disconnected defaults.

Scalar/scalar produces a scalar. Scalar/vector and vector/scalar broadcast
the scalar to XYZ; two vectors combine componentwise. Choose the appropriate
Scalar or XYZ Vector output type in the inspector. A type mismatch is
refused rather than reinterpreting a connected vector. Wire **Motion Vector**
between typed math nodes; use **Motion X / Y / Z** component outputs on
existing individual Object transform sockets. Absolute/Relative mode on the
final connected provider determines how its scalar signal applies to the
Object channel (existing native pixel/degree/percentage semantics). No keys
are added. Input generator Hold and interval still apply; if an upstream
signal is unavailable, the affected result is unavailable and the animation
operation is bypassed. Muted signal branches do not substitute defaults.

Divide is ordered A/B. An exact or near-zero denominator (absolute value at
most 1e-12) yields zero for that component only, not NaN/Infinity. Arithmetic
results are finite and bounded to ±1e12 before existing target-specific
clamps. The inspector samples the actual connected graph at the current time.
Graph evaluation compiles a bounded typed signal tree into the native layer
animation operation and evaluates it each frame, not a baked key sequence.
Legacy Motion documents omit the new optional fields unchanged.

The scoped MCP workflow catalog exposes these actual node kinds and
configureMotion with native typed settings and generator controls. The
existing authorized Object Layer binding and native Connect operation remain
the only route to a layer. No arbitrary expression or source-code execution.
