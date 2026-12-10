struct Params {
  width: u32, height: u32, hdr: u32, parameter_count: u32,
  time_seconds: f32, stage_index: u32, pad0: u32, pad1: u32,
  values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var original_tex: texture_2d<f32>;

fn p(i: u32) -> f32 { return params.values[i / 4u][i % 4u]; }

// The separable 7-tap sigma-1 Gaussian, normalized to finite ±3 support.
fn gaussian_weight(offset: i32) -> f32 {
  switch offset {
    case -3, 3: { return 0.0044330482; }
    case -2, 2: { return 0.0540055826; }
    case -1, 1: { return 0.2420362294; }
    default: { return 0.3990502797; }
  }
}

fn load_clamped(tex: texture_2d<f32>, pos: vec2<i32>) -> vec4<f32> {
  let hi = vec2<i32>(i32(params.width) - 1, i32(params.height) - 1);
  return textureLoad(tex, clamp(pos, vec2<i32>(0), hi), 0);
}

fn horizontal_straight_rgb(pos: vec2<i32>) -> vec3<f32> {
  var sum = vec3<f32>(0.0);
  for (var dx = -3; dx <= 3; dx = dx + 1) {
    let sample = load_clamped(source_tex, pos + vec2<i32>(dx, 0));
    if sample.a > 0.0 {
      sum += sample.rgb / sample.a * gaussian_weight(dx);
    }
  }
  return sum;
}

fn vertical_gaussian(pos: vec2<i32>) -> vec3<f32> {
  var sum = vec3<f32>(0.0);
  for (var dy = -3; dy <= 3; dy = dy + 1) {
    sum += load_clamped(source_tex, pos + vec2<i32>(0, dy)).rgb * gaussian_weight(dy);
  }
  return sum;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let pos = vec2<i32>(gid.xy);
  if params.stage_index == 0u {
    textureStore(output_tex, pos, vec4<f32>(horizontal_straight_rgb(pos), 1.0));
    return;
  }

  let source = textureLoad(original_tex, pos, 0);
  let amount = clamp(p(0u), 0.0, 4000.0) / 50.0;
  if amount == 0.0 || source.a == 0.0 {
    textureStore(output_tex, pos, source);
    return;
  }
  let source_straight = source.rgb / source.a;
  let blur = vertical_gaussian(pos);
  let sharpened = max(source_straight + (source_straight - blur) * amount, vec3<f32>(0.0));
  textureStore(output_tex, pos, vec4<f32>(sharpened * source.a, source.a));
}
