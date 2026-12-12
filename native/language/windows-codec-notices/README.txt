AetherFlow Windows caption codec notices
=======================================

The Windows caption runtime includes PyAV and its bundled FFmpeg codec libraries.
PyAV's BSD binding license does not describe the licenses of those libraries.
Original upstream COPYING/LICENSE/NOTICE/PATENTS texts for the referenced codec
source packages are retained in this directory, alongside PyAV's own notice in
../av. The exact linked library versions, configure flags and license statements
are written to ACTUAL-BUILD.json by the native Windows build.

SOURCE-INFO.json records the pinned upstream FFmpeg recipe reference, the
FFmpeg 8.1.3 source reference, and source archive URLs/checksums. The listed source archives were fetched and their
SHA-256 digests verified when these notices were prepared. The runtime binaries
remain identified by the separately enrolled runtime file inventory. A recipe
reference alone is not a claim that a third-party wheel is reproducibly built.
Corresponding source archives are preserved with the maintainer build evidence;
retain source availability and these notices when redistributing the package.
No blanket licensing or platform acceptance claim is made by this notice.

No model weights are included in this codec/runtime package. Speech and
translation models are downloaded separately from their pinned upstream sources.

Runtime support notices also retain primary upstream GCC runtime license and
runtime exception, MinGW winpthreads, GNU libiconv, zlib and Netflix VMAF license texts.
SOURCE-INFO.json distinguishes direct primary notice references from verified
source archives and identifies unproven exact binary source revisions.
