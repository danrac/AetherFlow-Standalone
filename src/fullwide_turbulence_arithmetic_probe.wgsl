// Test-only raw binary64 arithmetic probe. Records are [a.lo, a.hi, b.lo, b.hi, op],
// with op=0 for multiply and op=1 for divide. Results preserve raw W64 bits.
@group(0) @binding(4) var<storage, read> fullwide_probe_input: array<u32>;
@group(0) @binding(5) var<storage, read_write> fullwide_probe_output: array<u32>;

@compute @workgroup_size(64)
fn wide_turbulence_arithmetic_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let record = gid.x * 5u;
    let count = arrayLength(&fullwide_probe_input) / 5u;
    if gid.x >= count { return; }
    let a = W64(fullwide_probe_input[record], fullwide_probe_input[record + 1u]);
    let b = W64(fullwide_probe_input[record + 2u], fullwide_probe_input[record + 3u]);
    let operation = fullwide_probe_input[record + 4u];
    var result = W64_ZERO;
    if operation == 0u {
        result = w64_mul(a, b);
    } else {
        result = w64_div(a, b);
    }
    fullwide_probe_output[gid.x * 2u] = result.lo;
    fullwide_probe_output[gid.x * 2u + 1u] = result.hi;
}
