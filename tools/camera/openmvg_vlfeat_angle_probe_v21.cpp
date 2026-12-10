// Test-only oracle for the exact VLFeat gradient-angle expression used by
// `vl_sift_update_gradient`: atan2 returns float, `2 * VL_PI` is double, and
// the sum rounds to float before `vl_mod_2pi_f` receives it.
#include <cstdint>
#include <cstdio>
#include <cstring>

extern "C" {
#include "mathop.h"
}

struct Case {
  float gy;
  float gx;
};

static float pinned_gradient_angle(float gy, float gx) {
  return vl_mod_2pi_f(vl_fast_atan2_f(gy, gx) + 2 * VL_PI);
}

static float float_constant_control(float gy, float gx) {
  return vl_mod_2pi_f(vl_fast_atan2_f(gy, gx) + static_cast<float>(2 * VL_PI));
}

static uint32_t bits(float value) {
  uint32_t result;
  std::memcpy(&result, &value, sizeof(result));
  return result;
}

int main() {
  const Case cases[] = {
      {0.06125640869140625f, -0.6833248138427734f},
      {1.0f, 0.0f},
      {-1.0f, 0.0f},
      {0.0f, -1.0f},
      {0x1p-20f, -1.0f},
      {-0x1p-20f, -1.0f},
      {0x1p-20f, 1.0f},
      {-0x1p-20f, 1.0f},
      {1.0f, -0x1p-20f},
      {-1.0f, -0x1p-20f},
  };
  for (const Case &sample : cases) {
    const float raw = vl_fast_atan2_f(sample.gy, sample.gx);
    std::printf("%08x %08x %08x\n", bits(raw),
                bits(pinned_gradient_angle(sample.gy, sample.gx)),
                bits(float_constant_control(sample.gy, sample.gx)));
  }
}
