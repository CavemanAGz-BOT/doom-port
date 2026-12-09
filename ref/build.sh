#!/bin/sh
# Builds the reference (ref/build/doomref) with the image's gcc.
set -eu
cd "$(dirname "$0")"
make -s -j"$(nproc 2>/dev/null || echo 4)" CC=gcc build/doomref >/dev/null
