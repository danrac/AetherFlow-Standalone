// Independent Gaussian scale-space oracle using the pinned OpenMVG 2.1 VLFeat
// implementation. Input is a deterministic u8 grayscale image, matching the
// exact byte domain consumed by SIFT_Image_describer after ReadImage.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <vector>

extern "C" {
#include "sift.h"
}

static bool write_u32(FILE *file, uint32_t value) {
  return std::fwrite(&value, sizeof(value), 1, file) == 1;
}

static bool write_floats(FILE *file, const float *values, size_t count) {
  return std::fwrite(values, sizeof(float), count, file) == count;
}

int main(int argc, char **argv) {
  if (argc != 4 && argc != 5) return 2;
  const int width = std::atoi(argv[1]);
  const int height = std::atoi(argv[2]);
  if (width < 64 || height < 64) return 3;

  std::vector<float> input(static_cast<size_t>(width) * height);
  for (int y = 0; y < height; ++y) {
    for (int x = 0; x < width; ++x) {
      const uint32_t i = static_cast<uint32_t>(y * width + x);
      const uint8_t gray = static_cast<uint8_t>(
          (static_cast<uint32_t>(x) * 13u + static_cast<uint32_t>(y) * 3u) & 255u);
      input[i] = static_cast<float>(gray);
    }
  }

  vl_constructor();
  VlSiftFilt *filter = vl_sift_new(width, height, 6, 3, 0);
  if (filter == nullptr) return 4;
  if (vl_sift_process_first_octave(filter, input.data()) != VL_ERR_OK) {
    vl_sift_delete(filter);
    vl_destructor();
    return 5;
  }

  FILE *out = std::fopen(argv[3], "wb");
  if (out == nullptr) {
    vl_sift_delete(filter);
    vl_destructor();
    return 7;
  }
  bool ok = std::fwrite("VLSP21\0\0", 1, 8, out) == 8 && write_u32(out, 6);
  for (int octave = 0; ok && octave < 6; ++octave) {
    const uint32_t octave_width = static_cast<uint32_t>(vl_sift_get_octave_width(filter));
    const uint32_t octave_height = static_cast<uint32_t>(vl_sift_get_octave_height(filter));
    ok = write_u32(out, octave_width) && write_u32(out, octave_height);
    for (int scale = filter->s_min; ok && scale <= filter->s_max; ++scale) {
      ok = write_floats(out, vl_sift_get_octave(filter, scale),
                        static_cast<size_t>(octave_width) * octave_height);
    }
    // VLFeat materializes DoG levels as part of detection, not octave setup.
    if (ok) vl_sift_detect(filter);
    const size_t dog_pixels = static_cast<size_t>(octave_width) * octave_height;
    for (int scale = filter->s_min; ok && scale < filter->s_max; ++scale) {
      ok = write_floats(out,
                        filter->dog + dog_pixels * static_cast<size_t>(scale - filter->s_min),
                        dog_pixels);
    }
    if (octave + 1 < 6 && vl_sift_process_next_octave(filter) != VL_ERR_OK) ok = false;
  }
  std::fclose(out);
  vl_sift_delete(filter);

  // Optional diagnostic dump for the first Gaussian's actual pinned filter
  // coefficients and vertical (transposed) intermediate, used to separate
  // coefficient/input/border errors from GPU dispatch-order differences.
  if (ok && argc == 5) {
    VlSiftFilt *debug = vl_sift_new(width, height, 6, 3, 0);
    if (debug == nullptr) {
      vl_destructor();
      return 9;
    }
    debug->s_max = debug->s_min;
    if (vl_sift_process_first_octave(debug, input.data()) != VL_ERR_OK) {
      vl_sift_delete(debug);
      vl_destructor();
      return 10;
    }
    FILE *debug_out = std::fopen(argv[4], "wb");
    if (debug_out == nullptr) {
      vl_sift_delete(debug);
      vl_destructor();
      return 11;
    }
    ok = std::fwrite("VLDBG21\0", 1, 8, debug_out) == 8
        && std::fwrite(&debug->gaussFilterSigma, sizeof(double), 1, debug_out) == 1
        && write_u32(debug_out, static_cast<uint32_t>(debug->gaussFilterWidth))
        && write_u32(debug_out, static_cast<uint32_t>(width))
        && write_u32(debug_out, static_cast<uint32_t>(height))
        && write_floats(debug_out, debug->gaussFilter,
                        2 * debug->gaussFilterWidth + 1)
        && write_floats(debug_out, debug->temp,
                        static_cast<size_t>(width) * height)
        && write_floats(debug_out, vl_sift_get_octave(debug, -1),
                        static_cast<size_t>(width) * height)
        && write_floats(debug_out, input.data(),
                        static_cast<size_t>(width) * height);
    std::fclose(debug_out);
    vl_sift_delete(debug);
  }
  vl_destructor();
  return ok ? 0 : 8;
}
