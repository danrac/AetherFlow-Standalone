// Independently authored AetherFlow ABI adapter; no Blender or GPL source.
#pragma once
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct {
  const double *positions; // vertex_count * 3, welded native positions
  const uint32_t *triangles; // triangle_count * 3
  const double *corners; // triangle_count * 3 * 5: UV, XYZ normal
  uint32_t vertex_count, triangle_count;
} AfsBooleanMesh;
typedef struct AfsBooleanResult AfsBooleanResult;
// 0 union, 1 difference, 2 intersection. Status: 0 success,
// 1 invalid/bounded input, 2 backend rejects input, 3 empty result,
// 4 output budget, 5 invalid backend output, 6 C++ exception.
int afs_manifold_boolean(const AfsBooleanMesh*,const AfsBooleanMesh*,uint32_t,AfsBooleanResult**);
void afs_manifold_free(AfsBooleanResult*);
uint32_t afs_manifold_vertex_count(const AfsBooleanResult*);
uint32_t afs_manifold_triangle_count(const AfsBooleanResult*);
double afs_manifold_volume(const AfsBooleanResult*);
// Copy resolved welded geometry, per-corner interpolated attributes, and
// per-triangle provenance (source operand 0/1, original face index).
int afs_manifold_copy(const AfsBooleanResult*,double*,uint32_t*,double*,uint32_t*,uint32_t*);
#ifdef __cplusplus
}
#endif
