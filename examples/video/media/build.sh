#!/bin/sh
# Makes the library that decodes and exports, next to this file or in the folder given.
#   examples/video/media/build.sh && LIBRARY_PATH=examples/video/media amy run examples/video/main.amy clip.mp4 ...
set -e
here=$(cd "$(dirname "$0")" && pwd)
to=${1:-$here}
clang -O2 -fobjc-arc -Wall -Wextra -shared -o "$to/libamymedia.dylib" -Wl,-install_name,"$to/libamymedia.dylib" "$here/media.m" \
  -framework AVFoundation -framework AppKit -framework Accelerate -framework AudioToolbox -framework CoreImage -framework CoreMedia -framework CoreVideo -framework CoreGraphics -framework QuartzCore -framework ImageIO -framework UniformTypeIdentifiers
