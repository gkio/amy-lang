#!/bin/sh
# Cuts some clips and sounds out of "Tears of Steel" for the editor, and opens it with them. Needs ffmpeg and macOS.
#   examples/studio/footage.sh [folder]
# The first time, it loads the film (355 MB). The folder is build/studio if none is given, which git ignores.
# (CC) Blender Foundation | mango.blender.org, CC BY 3.0. Its music, by Joram Letwory (www.tearsofsteel.org), is CC BY-ND:
# show the result to yourself, and do not publish it with this cut of the music.
set -e
here=$(cd "$(dirname "$0")" && pwd)
to=${1:-$here/../../build/studio}
mkdir -p "$to/clips"
film=$to/tos.mov
[ -f "$film" ] || { curl -fL --progress-bar -o "$film.part" https://download.blender.org/demo/movies/ToS/tears_of_steel_720p.mov && mv "$film.part" "$film"; }

video() {
  [ -f "$to/clips/$1.mp4" ] || ffmpeg -v error -y -ss "$2" -t "$3" -i "$film" -vf "crop=950:534,scale=1280:720:flags=lanczos,fps=24" \
    -c:v h264_videotoolbox -b:v 9M -g 12 -c:a aac -b:a 160k "$to/clips/$1.mp4"
}
sound() { [ -f "$to/clips/$1.m4a" ] || ffmpeg -v error -y -ss "$2" -t "$3" -i "$film" -vn -c:a aac -b:a 160k "$to/clips/$1.m4a"; }
video launch 6 14 & video skyline 16.5 6 & video bridge 26 16 & video lab 52 8 & wait
video dome 216 8 & video face 296 10 & video robot 350 9 & video mech 378 12 & video battle 402 14 & wait
sound riser 9 8 & sound voice 26 24 & sound score 206 34 & sound impact 398 12 & wait

"$here/../video/media/build.sh" "$to"
LIBRARY_PATH=$to exec "${AMY:-amy}" run "$here/main.amy" "$to"/clips/*.mp4 "$to"/clips/*.m4a
