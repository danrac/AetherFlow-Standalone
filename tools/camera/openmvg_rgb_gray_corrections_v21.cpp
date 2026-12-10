// Exhaustive oracle for the pinned OpenMVG 2.1 Convert<RGBColor,u8> template.
// Compile with the same Release optimization flags as the pinned OpenMVG build.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <vector>

#include "openMVG/image/image_converter.hpp"

static bool write_u32_le(FILE *file, uint32_t value) {
  const uint8_t bytes[4] = {
      static_cast<uint8_t>(value),
      static_cast<uint8_t>(value >> 8),
      static_cast<uint8_t>(value >> 16),
      static_cast<uint8_t>(value >> 24)};
  return std::fwrite(bytes, sizeof(bytes), 1, file) == 1;
}

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  std::vector<uint32_t> corrections((1u << 24) / 32u, 0u);
  uint64_t changed = 0;
  uint64_t upward = 0;
  for (uint32_t red = 0; red < 256; ++red) {
    for (uint32_t green = 0; green < 256; ++green) {
      for (uint32_t blue = 0; blue < 256; ++blue) {
        const openMVG::image::RGBColor color(
            static_cast<uint8_t>(red), static_cast<uint8_t>(green), static_cast<uint8_t>(blue));
        uint8_t gray = 0;
        openMVG::image::Convert<openMVG::image::RGBColor, uint8_t>(color, gray);
        const uint32_t rational_floor = (30u * red + 59u * green + 11u * blue) / 100u;
        const uint32_t index = red * 65536u + green * 256u + blue;
        if (gray < rational_floor) {
          corrections[index / 32u] |= 1u << (index % 32u);
          ++changed;
        } else if (gray > rational_floor) {
          ++upward;
        }
      }
    }
  }
  FILE *out = std::fopen(argv[1], "wb");
  if (out == nullptr) return 3;
  bool ok = std::fwrite("OMVGGRAY21", 1, 10, out) == 10;
  for (uint32_t word : corrections) ok = ok && write_u32_le(out, word);
  std::fclose(out);
  std::fprintf(stderr, "corrections=%llu upward=%llu\n",
               static_cast<unsigned long long>(changed),
               static_cast<unsigned long long>(upward));
  return ok ? 0 : 4;
}
