// Independent fixture generator for the pinned OpenMVG 2.1 AUTO SIFT matcher.
// It emits real CascadeHasher bucket/hash records and the NN=2 squared-L2
// ratio result so the GPU candidate stage can be checked against the library.
#include <cstdint>
#include <cstdio>
#include <limits>
#include <vector>

#include "openMVG/matching/cascade_hasher.hpp"
#include "openMVG/matching/matching_filters.hpp"

namespace {
bool write_u32(FILE *file, uint32_t value) {
  const uint8_t bytes[4] = {
      static_cast<uint8_t>(value),
      static_cast<uint8_t>(value >> 8),
      static_cast<uint8_t>(value >> 16),
      static_cast<uint8_t>(value >> 24)};
  return std::fwrite(bytes, sizeof(bytes), 1, file) == 1;
}

bool write_bytes(FILE *file, const uint8_t *values, size_t count) {
  return std::fwrite(values, 1, count, file) == count;
}

using DescriptorMatrix = Eigen::Matrix<uint8_t, Eigen::Dynamic, Eigen::Dynamic,
                                       Eigen::RowMajor>;

void set_record(const openMVG::matching::HashedDescription &hashed,
                uint32_t *record) {
  for (uint32_t bit = 0; bit < 128; ++bit) {
    if (hashed.hash_code[bit]) record[bit / 32] |= 1u << (bit % 32);
  }
  for (uint32_t group = 0; group < 6; ++group) {
    record[4 + group] = hashed.bucket_ids[group];
  }
}
}  // namespace

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  constexpr uint32_t query_count = 8;
  constexpr uint32_t database_count = 769;  // crosses three 256-item GPU chunks
  DescriptorMatrix database(database_count, 128);
  DescriptorMatrix queries(query_count, 128);
  for (uint32_t row = 0; row < database_count; ++row) {
    for (uint32_t column = 0; column < 128; ++column) {
      database(row, column) = static_cast<uint8_t>(
          row * 73u + column * 29u + row * column * 7u + (row >> 2));
    }
  }
  constexpr uint32_t selected[query_count] = {17, 258, 700, 31, 514, 99, 768, 420};
  for (uint32_t row = 0; row < query_count; ++row) {
    queries.row(row) = database.row(selected[row]);
  }

  openMVG::matching::CascadeHasher hasher;
  if (!hasher.Init()) return 3;
  const Eigen::VectorXf mean =
      openMVG::matching::CascadeHasher::GetZeroMeanDescriptor(database);
  const auto hashed_queries = hasher.CreateHashedDescriptions(queries, mean);
  const auto hashed_database = hasher.CreateHashedDescriptions(database, mean);
  openMVG::matching::IndMatches neighbors;
  std::vector<int> distances;
  hasher.Match_HashedDescriptions(hashed_queries, queries, hashed_database,
                                 database, &neighbors, &distances, 2);
  std::vector<int> accepted;
  openMVG::matching::NNdistanceRatio(distances.cbegin(), distances.cend(), 2,
                                     accepted, 0.8f * 0.8f);
  std::vector<uint32_t> result(query_count,
                               std::numeric_limits<uint32_t>::max());
  for (int index : accepted) {
    const auto &match = neighbors[static_cast<size_t>(index) * 2];
    result[static_cast<size_t>(match.i_)] = static_cast<uint32_t>(match.j_);
  }

  FILE *file = std::fopen(argv[1], "wb");
  if (file == nullptr) return 4;
  bool ok = std::fwrite("OMVCM21\0", 1, 8, file) == 8 &&
            write_u32(file, query_count) && write_u32(file, database_count) &&
            write_bytes(file, queries.data(), query_count * 128) &&
            write_bytes(file, database.data(), database_count * 128);
  std::vector<uint32_t> records(static_cast<size_t>(query_count) * 12, 0);
  for (uint32_t index = 0; index < query_count; ++index) {
    set_record(hashed_queries.hashed_desc[index], records.data() + index * 12);
  }
  for (uint32_t word : records) ok = ok && write_u32(file, word);
  records.assign(static_cast<size_t>(database_count) * 12, 0);
  for (uint32_t index = 0; index < database_count; ++index) {
    set_record(hashed_database.hashed_desc[index], records.data() + index * 12);
  }
  for (uint32_t word : records) ok = ok && write_u32(file, word);
  for (uint32_t index : result) ok = ok && write_u32(file, index);
  std::fclose(file);
  return ok ? 0 : 5;
}
