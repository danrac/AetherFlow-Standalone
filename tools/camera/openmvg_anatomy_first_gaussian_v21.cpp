// Independent first-octave Anatomy Gaussian oracle using pinned OpenMVG 2.1
// ImageGaussianFilter on the exact 8-bit-gray-to-float input plane.
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>

#include "openMVG/image/image_filtering.hpp"

int main(int argc, char **argv) {
  if (argc != 4) return 2;
  const int width = std::atoi(argv[1]);
  const int height = std::atoi(argv[2]);
  if (width <= 0 || height <= 0) return 3;

  // Mirrors GaussianScaleSpaceParams defaults in
  // features/sift/hierarchical_gaussian_scale_space.hpp: sigma_min=1.6f,
  // sigma_in=0.5f, delta_min=1.0f. The float expression is then passed to
  // ImageGaussianFilter's double sigma parameter, as SetImage does.
  const float sigma_f32 = std::sqrt(1.6f * 1.6f - 0.5f * 0.5f);
  const double sigma = static_cast<double>(sigma_f32);
  openMVG::image::Image<float> input(width, height);
  for (int y = 0; y < height; ++y) {
    for (int x = 0; x < width; ++x) {
      const uint8_t gray = static_cast<uint8_t>((x * 13 + y * 3) % 256);
      input(y, x) = static_cast<float>(gray) / 255.0f;
    }
  }

  openMVG::image::Image<float> output;
  openMVG::image::ImageGaussianFilter(input, sigma, output);
  std::ofstream file(argv[3], std::ios::binary);
  if (!file) return 4;
  const uint32_t dims[2] = {static_cast<uint32_t>(width),
                            static_cast<uint32_t>(height)};
  file.write(reinterpret_cast<const char *>(dims), sizeof(dims));
  file.write(reinterpret_cast<const char *>(&sigma_f32), sizeof(sigma_f32));
  file.write(reinterpret_cast<const char *>(output.data()),
             static_cast<std::streamsize>(width) * height * sizeof(float));
  return file ? 0 : 5;
}
