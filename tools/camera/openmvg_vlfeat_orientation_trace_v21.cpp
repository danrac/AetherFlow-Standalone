// Test-only stable-identity trace of pinned OpenMVG 2.1 VLFeat keypoints and
// full double orientation angles before SIOPointFeature casts the angle to f32.
// It computes RootSIFT with the original double angle, serialized f32 angle,
// and the actual GPU f32 orientation to isolate orientation precision.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cmath>
#include <numeric>
#include <vector>
#include <algorithm>

extern "C" {
#include "sift.h"
#include "mathop.h"
}

static bool write_u32(FILE *file, uint32_t value) {
  const uint8_t bytes[4] = {
      static_cast<uint8_t>(value), static_cast<uint8_t>(value >> 8),
      static_cast<uint8_t>(value >> 16), static_cast<uint8_t>(value >> 24)};
  return std::fwrite(bytes, 1, 4, file) == 4;
}
static bool write_f32(FILE *file, float value) {
  uint32_t bits;
  std::memcpy(&bits, &value, sizeof(bits));
  return write_u32(file, bits);
}
static bool write_f64(FILE *file, double value) {
  uint64_t bits;
  std::memcpy(&bits, &value, sizeof(bits));
  return write_u32(file, static_cast<uint32_t>(bits)) &&
         write_u32(file, static_cast<uint32_t>(bits >> 32));
}

static bool write_rootsift(FILE *file, VlSiftFilt *filter,
                           const VlSiftKeypoint *key, double angle) {
  vl_sift_pix descriptor[128];
  vl_sift_calc_keypoint_descriptor(filter, descriptor, key, angle);
  const float sum = std::accumulate(descriptor, descriptor + 128, 0.0f);
  for (int index = 0; index < 128; ++index) {
    const auto byte = static_cast<uint8_t>(512.f * std::sqrt(descriptor[index] / sum));
    if (std::fwrite(&byte, 1, 1, file) != 1) return false;
  }
  return true;
}

static bool write_raw_descriptor(FILE *file, int octave, int key_index,
                                 int orientation, int angle_variant,
                                 VlSiftFilt *filter,
                                 const VlSiftKeypoint *key, double angle) {
  vl_sift_pix descriptor[128];
  vl_sift_calc_keypoint_descriptor(filter, descriptor, key, angle);
  const float sum = std::accumulate(descriptor, descriptor + 128, 0.0f);
  std::fprintf(file, "%d,%d,%d,%d", octave, key_index, orientation,
               angle_variant);
  for (int index = 0; index < 128; ++index) {
    uint32_t value_bits;
    std::memcpy(&value_bits, descriptor + index, sizeof(value_bits));
    std::fprintf(file, ",%08x", value_bits);
  }
  for (int index = 0; index < 128; ++index) {
    const auto byte = static_cast<uint8_t>(
        512.f * std::sqrt(descriptor[index] / sum));
    std::fprintf(file, ",%u", static_cast<unsigned>(byte));
  }
  std::fputc('\n', file);
  return !std::ferror(file);
}

static double pinned_fast_expn(VlSiftFilt const *filter, double x) {
  if (x > 25.0) return 0.0;
  x *= 256.0 / 25.0;
  const int i = static_cast<int>(vl_floor_d(x));
  const double r = x - i;
  const double a = filter->expn_tab[i];
  const double b = filter->expn_tab[i + 1];
  return a + r * (b - a);
}

int main(int argc, char **argv) {
  if (argc != 9) return 2;
  const int width = std::atoi(argv[1]);
  const int height = std::atoi(argv[2]);
  const float gpu_angles[2] = {std::strtof(argv[7], nullptr),
                               std::strtof(argv[8], nullptr)};
  if (width < 64 || height < 64) return 3;
  FILE *input_file = std::fopen(argv[3], "rb");
  if (input_file == nullptr) return 4;
  std::vector<uint8_t> bytes(static_cast<size_t>(width) * height);
  const bool input_ok = std::fread(bytes.data(), 1, bytes.size(), input_file) == bytes.size();
  std::fclose(input_file);
  if (!input_ok) return 5;
  std::vector<float> input(bytes.size());
  for (size_t i = 0; i < bytes.size(); ++i) input[i] = static_cast<float>(bytes[i]);

  vl_constructor();
  VlSiftFilt *filter = vl_sift_new(width, height, 6, 3, 0);
  if (filter == nullptr) { vl_destructor(); return 6; }
  vl_sift_set_edge_thresh(filter, 10.0);
  // Keep the same SIFT_Image_describer NORMAL preset expression and float input.
  const float peak_threshold = 0.04f;
  vl_sift_set_peak_thresh(filter, 255 * peak_threshold / 3);
  if (vl_sift_process_first_octave(filter, input.data()) != VL_ERR_OK) {
    vl_sift_delete(filter); vl_destructor(); return 7;
  }

  FILE *out = std::fopen(argv[4], "wb+");
  if (out == nullptr) { vl_sift_delete(filter); vl_destructor(); return 8; }
  FILE *coordinate_trace = std::fopen(argv[5], "w");
  if (coordinate_trace == nullptr) { std::fclose(out); vl_sift_delete(filter); vl_destructor(); return 10; }
  std::fprintf(coordinate_trace, "# pinned VLFeat coordinate trace; octave,key_index,orientation,dx,dy,ct0,st0,SBP,W,x,y,sigma,angle,nx,ny,nt,window,mod,gradient_angle,theta,bin_x,bin_y,bin_t,target_x,target_y,target_t,weight_bits_axayt\n");
  FILE *raw_trace = std::fopen(argv[6], "w");
  if (raw_trace == nullptr) { std::fclose(coordinate_trace); std::fclose(out); vl_sift_delete(filter); vl_destructor(); return 11; }
  std::fprintf(raw_trace, "# pinned raw VLFeat descriptor; octave,key_index,orientation,angle_variant,128 float32 words,128 RootSIFT bytes\n");
  bool ok = std::fwrite("VLOA22\0\0", 1, 8, out) == 8 && write_u32(out, 0);
  uint32_t total = 0;
  int octave = 0;
  while (ok) {
    vl_sift_detect(filter);
    vl_sift_update_gradient(filter);
    const VlSiftKeypoint *keys = vl_sift_get_keypoints(filter);
    const int key_count = vl_sift_get_nkeypoints(filter);
    for (int key_index = 0; ok && key_index < key_count; ++key_index) {
      double angles[4] = {0.0, 0.0, 0.0, 0.0};
      const int angle_count = vl_sift_calc_keypoint_orientations(filter, angles, keys + key_index);
      for (int orientation = 0; ok && orientation < angle_count; ++orientation) {
        const VlSiftKeypoint &key = keys[key_index];
        ok = write_u32(out, static_cast<uint32_t>(octave)) &&
             write_u32(out, static_cast<uint32_t>(key_index)) &&
             write_u32(out, static_cast<uint32_t>(orientation)) &&
             write_u32(out, static_cast<uint32_t>(key.ix)) &&
             write_u32(out, static_cast<uint32_t>(key.iy)) &&
             write_u32(out, static_cast<uint32_t>(key.is)) &&
             write_f32(out, key.x) && write_f32(out, key.y) &&
             write_f32(out, key.sigma) && write_f64(out, angles[orientation]) &&
             write_rootsift(out, filter, &key, angles[orientation]) &&
             write_rootsift(out, filter, &key,
                            static_cast<double>(static_cast<float>(angles[orientation])));
        if (ok && orientation == 0 &&
            ((octave == 0 && key_index == 151) ||
             (octave == 4 && key_index == 0))) {
          const int target = octave == 0 ? 0 : 1;
          ok = write_raw_descriptor(raw_trace, octave, key_index, orientation,
                                    0, filter, &key, angles[orientation]) &&
               write_raw_descriptor(raw_trace, octave, key_index, orientation,
                                    1, filter, &key,
                                    static_cast<double>(static_cast<float>(angles[orientation]))) &&
               write_raw_descriptor(raw_trace, octave, key_index, orientation,
                                    2, filter, &key,
                                    static_cast<double>(gpu_angles[target]));
        }
        if (ok && ((octave == 0 && key_index == 151) || (octave == 4 && key_index == 0))) {
          const double magnif = filter->magnif;
          const double xper = std::pow(2.0, filter->o_cur);
          const double x = key.x / xper;
          const double y = key.y / xper;
          const double sigma = key.sigma / xper;
          const int xi = static_cast<int>(x + 0.5);
          const int yi = static_cast<int>(y + 0.5);
          const double st0 = std::sin(angles[orientation]);
          const double ct0 = std::cos(angles[orientation]);
          const double sbp = magnif * sigma + VL_EPSILON_D;
          const int window_radius = static_cast<int>(std::floor(std::sqrt(2.0) * sbp * 5.0 / 2.0 + 0.5));
          const int xo = 2, yo = 2 * filter->octave_width;
          const int so = 2 * filter->octave_width * filter->octave_height;
          const vl_sift_pix *pt = filter->grad + xi * xo + yi * yo + (key.is - filter->s_min - 1) * so;
          for (int dyi = std::max(-window_radius, 1 - yi);
               dyi <= std::min(window_radius, filter->octave_height - yi - 2); ++dyi) {
            for (int dxi = std::max(-window_radius, 1 - xi);
                 dxi <= std::min(window_radius, filter->octave_width - xi - 2); ++dxi) {
              const vl_sift_pix mod = *(pt + dxi * xo + dyi * yo);
              const vl_sift_pix gradient_angle = *(pt + dxi * xo + dyi * yo + 1);
              const vl_sift_pix theta = vl_mod_2pi_f(gradient_angle - angles[orientation]);
              const vl_sift_pix dx = xi + dxi - x;
              const vl_sift_pix dy = yi + dyi - y;
              const vl_sift_pix nx = (ct0 * dx + st0 * dy) / sbp;
              const vl_sift_pix ny = (-st0 * dx + ct0 * dy) / sbp;
              const vl_sift_pix nt = 8 * theta / (2 * VL_PI);
              const vl_sift_pix win = pinned_fast_expn(filter, (nx * nx + ny * ny) / (2.0 * filter->windowSize * filter->windowSize));
              const int bin_x = static_cast<int>(vl_floor_f(nx - 0.5f));
              const int bin_y = static_cast<int>(vl_floor_f(ny - 0.5f));
              const int bin_t = static_cast<int>(vl_floor_f(nt));
              const vl_sift_pix rx = nx - (bin_x + 0.5f);
              const vl_sift_pix ry = ny - (bin_y + 0.5f);
              const vl_sift_pix rt = nt - bin_t;
              for (int add_x = 0; add_x < 2; ++add_x) {
                for (int add_y = 0; add_y < 2; ++add_y) {
                  for (int add_t = 0; add_t < 2; ++add_t) {
                    const int tx = bin_x + add_x, ty = bin_y + add_y;
                    if (tx < -2 || tx >= 2 || ty < -2 || ty >= 2) continue;
                    const vl_sift_pix weight = win * mod * std::fabs(1 - add_x - rx)
                        * std::fabs(1 - add_y - ry) * std::fabs(1 - add_t - rt);
                    uint32_t weight_bits;
                    std::memcpy(&weight_bits, &weight, sizeof(weight_bits));
                    std::fprintf(coordinate_trace,
                        "%d,%d,%d,%d,%d,%.17g,%.17g,%.17g,%d,%.17g,%.17g,%.17g,%.17g,%.9g,%.9g,%.9g,%.9g,%.9g,%.9g,%.9g,%d,%d,%d,%d,%d,%d,%08x\n",
                        octave, key_index, orientation, dxi, dyi, ct0, st0, sbp,
                        window_radius, x, y, sigma, angles[orientation], nx, ny, nt,
                        win, mod, gradient_angle, theta, bin_x, bin_y, bin_t,
                        tx, ty, (bin_t + add_t) % 8, weight_bits);
                  }
                }
              }
            }
          }
        }
        ++total;
      }
    }
    if (!ok || octave + 1 >= 6 || vl_sift_process_next_octave(filter) != VL_ERR_OK) break;
    ++octave;
  }
  if (ok && std::fseek(out, 8, SEEK_SET) == 0) ok = write_u32(out, total);
  std::fclose(out);
  std::fclose(coordinate_trace);
  std::fclose(raw_trace);
  vl_sift_delete(filter);
  vl_destructor();
  return ok ? 0 : 9;
}
