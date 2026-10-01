# Local OpenMVG 2.1 CPU build

This record describes the developer runtime used to validate the camera-solve adapter and a local relocatable test bundle. It is not a production distribution recipe.

The source is OpenMVG tag `v2.1`, commit `01193a245ee3c36458e650b1cf4402caad8983ef`, checked out with its pinned submodules under `.tooling/openMVG-v2.1`. The local arm64 runtime is `.tooling/openmvg-runtime-v2.1`; it contains the seven CLI executables used by the adapter and `share/openMVG/sensor_width_camera_database.txt`. Build output, fetched sources, and the runtime are ignored by Git.

The Mac used CMake 4.3.3, Ninja 1.13.2, AppleClang 21, and Homebrew arm64 dependencies: Eigen 5.0.1, Ceres 2.2.0, SuiteSparse 7.12.1, METIS 5.1.0, TBB 2023.0, libpng 1.6.58, libtiff 4.7.1, libjpeg-turbo 3.1.4.1, glog 0.7.1, and gflags 2.3.0. OpenMVG's bundled Cereal, FLANN 1.8.4, CLP/CoinUtils, and Lemon are used. OpenMP, GUI tools, OpenGL examples, tests, and LiGT are disabled. LiGT is patent-encumbered in this upstream release and is unnecessary for this incremental engine.

Homebrew Eigen 5 needs C++14, while OpenMVG v2.1 sets C++11. The ignored local checkout has a one-line compatibility edit in `src/CMakeLists.txt` to request C++14. CMake also needs `CMAKE_POLICY_VERSION_MINIMUM=3.5` with CMake 4. Eigen's include path is set explicitly because this upstream CMake revision does not propagate the Homebrew Eigen5 include path correctly.

The configure and compile commands were:

```sh
cmake -S .tooling/openMVG-v2.1/src \
  -B .tooling/build-openmvg-v2.1 -G Ninja \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_INSTALL_PREFIX="$PWD/.tooling/openmvg-runtime-v2.1" \
  -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
  -DEIGEN3_INCLUDE_DIR=/opt/homebrew/include/eigen3 \
  -DOpenMVG_USE_LIGT=OFF \
  -DOpenMVG_BUILD_SOFTWARES=ON \
  -DOpenMVG_BUILD_GUI_SOFTWARES=OFF \
  -DOpenMVG_BUILD_OPENGL_EXAMPLES=OFF \
  -DOpenMVG_BUILD_TESTS=OFF \
  -DOpenMVG_USE_OPENMP=OFF

cmake --build .tooling/build-openmvg-v2.1 \
  --target openMVG_main_SfMInit_ImageListing \
    openMVG_main_ComputeFeatures openMVG_main_PairGenerator \
    openMVG_main_ComputeMatches openMVG_main_GeometricFilter \
    openMVG_main_SfM openMVG_main_ConvertSfM_DataFormat \
  --parallel 4
```

The raw developer runtime remains linked to `/opt/homebrew/opt` and must not be copied directly to a product release. `python3 tools/package_camera_tracking_test.py` creates `out/prototype/AetherFlow Camera Tracking Test 1.02.2.app` by copying the OpenMVG dependency closure into `Contents/Resources/OpenMVG/lib`, rewriting dylib references to `@loader_path`, including source license texts and a machine-readable manifest, then ad-hoc signing and verifying the app. The test bundle contains 21 dylibs and has zero remaining Homebrew references according to `otool -L`. This verifies relocation and loading on this arm64 Mac only. It does not establish notarization, Windows support, or redistribution clearance; the bundled manifest explicitly marks independent license review as pending. FFmpeg/FFprobe are intentionally not bundled because the host build is GPL-configured; installs still prefer AVFoundation and use external FFmpeg only when available.

OpenMVG and its bundled dependency notices are in the pinned source's `LICENSE` and `COPYRIGHT.md`. The package script copies license/notice files from each of the 21 Homebrew formula dependency versions it included, and records hashes and versions in `Contents/Resources/OpenMVG-RUNTIME-MANIFEST.json`. Eigen is compiled with `EIGEN_MPL2_ONLY`. This inventory is not legal advice or approval; a reviewer still needs to confirm each dependency's redistribution obligations, including the bundled sensor database, before any public release.
