// Input source profile; metadata is scalar and bounded on host. The shader
// transforms straight RGB before premultiplication and linear-light sampling.
struct ProfileParams {
    rows: array<vec4<f32>, 3>,
    curves: array<vec4<f32>, 6>,
}
fn profile_curve(value: f32, curve: vec4<f32>, toe: vec4<f32>) -> f32 {
    if all(curve == vec4<f32>(1.0, 1.0, 0.0, 1.0)) && all(toe == vec4<f32>(0.0)) {
        return value;
    }
    let x = abs(value);
    var y = curve.w * x + toe.z;
    if x >= toe.x {
        y = pow(max(curve.y * x + curve.z, 0.0), curve.x) + toe.y;
    }
    return select(-y, y, value >= 0.0);
}
fn profile_to_working(rgb: vec3<f32>, profile: ProfileParams) -> vec3<f32> {
    let linear = vec3<f32>(
        profile_curve(rgb.x, profile.curves[0], profile.curves[1]),
        profile_curve(rgb.y, profile.curves[2], profile.curves[3]),
        profile_curve(rgb.z, profile.curves[4], profile.curves[5]));
    return vec3<f32>(dot(profile.rows[0].xyz, linear),
                     dot(profile.rows[1].xyz, linear),
                     dot(profile.rows[2].xyz, linear));
}
fn profile_finite(rgb: vec3<f32>) -> bool {
    let exponent = bitcast<vec3<u32>>(rgb) & vec3<u32>(0x7f800000u);
    return all(exponent != vec3<u32>(0x7f800000u));
}
