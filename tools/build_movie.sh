#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p target/release .tooling/swift-module-cache
/usr/bin/swiftc -O -parse-as-library -target arm64-apple-macos13.0 -module-cache-path .tooling/swift-module-cache native/Movie.swift native/VectorArtwork.swift -o target/release/afs-movie
