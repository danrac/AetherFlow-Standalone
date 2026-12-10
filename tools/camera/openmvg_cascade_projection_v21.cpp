// Emit OpenMVG 2.1 CascadeHasher's deterministic float projection matrices.
//
// Build with the same C++ standard library as the pinned OpenMVG runtime:
//   clang++ -std=c++17 -O2 tools/camera/openmvg_cascade_projection_v21.cpp -o /tmp/omvg-projection
//   /tmp/omvg-projection tools/camera/openmvg-cascade-v21.bin
//
// The format is little-endian: 8-byte magic, three u32 dimensions, followed
// by row-major f32 primary[128x128] and secondary[6x10x128]. The matrices are
// independent of image data and reflect `CascadeHasher::Init()` defaults.

#include <array>
#include <cstdint>
#include <cstring>
#include <fstream>
#include <iostream>
#include <random>
#include <string>
#include <vector>

namespace {
void write_u32(std::ostream& stream, std::uint32_t value) {
  const std::array<unsigned char, 4> bytes{{
      static_cast<unsigned char>(value),
      static_cast<unsigned char>(value >> 8),
      static_cast<unsigned char>(value >> 16),
      static_cast<unsigned char>(value >> 24),
  }};
  stream.write(reinterpret_cast<const char*>(bytes.data()), bytes.size());
}

void write_f32(std::ostream& stream, float value) {
  std::uint32_t bits = 0;
  static_assert(sizeof(bits) == sizeof(value), "32-bit float required");
  std::memcpy(&bits, &value, sizeof(bits));
  write_u32(stream, bits);
}
}  // namespace

int main(int argc, char** argv) {
  if (argc != 2) {
    std::cerr << "usage: openmvg_cascade_projection_v21 OUTPUT.bin\n";
    return 2;
  }
  std::ofstream output(argv[1], std::ios::binary | std::ios::trunc);
  if (!output) {
    std::cerr << "cannot open projection output\n";
    return 1;
  }

  output.write("OMVGCH21", 8);
  write_u32(output, 128);  // primary hash bits
  write_u32(output, 6);    // bucket groups
  write_u32(output, 10);   // bucket bits per group

  std::mt19937 generator(std::mt19937::default_seed);
  std::normal_distribution<> normal(0.0, 1.0);
  // Eigen's MatrixXf assignment stores these generated doubles as f32.
  for (std::uint32_t row = 0; row < 128; ++row) {
    for (std::uint32_t column = 0; column < 128; ++column) {
      write_f32(output, static_cast<float>(normal(generator)));
    }
  }
  for (std::uint32_t group = 0; group < 6; ++group) {
    for (std::uint32_t bit = 0; bit < 10; ++bit) {
      for (std::uint32_t column = 0; column < 128; ++column) {
        write_f32(output, static_cast<float>(normal(generator)));
      }
    }
  }
  output.flush();
  if (!output) {
    std::cerr << "failed writing projection data\n";
    return 1;
  }
  return 0;
}
