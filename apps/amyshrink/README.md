# AmyShrink

Makes videos smaller at top quality, and measures every frame of the result before it gets its name. Written in Amy; the
encoding itself is done by FFmpeg, x264 and x265. Everything stays on your computer.

```sh
amy build apps/amyshrink/main.amy -o amyshrink      # needs ffmpeg and ffprobe when it runs
./amyshrink holiday.mov                             # writes holiday.mp4 beside it
./amyshrink recordings/ --output small/             # a whole folder
./amyshrink holiday.mov --dry-run                   # what would come out?
./amyshrink inspect holiday.mov                     # what is in it?
```

```
holiday.mov -> holiday.mp4
  22.1 MB -> 3.2 MB, 85.3 % smaller, in 30.6 s (1.9 s of it checking)
  video 0: 120 frames measured, 44.7 dB on average and 44.0 dB at worst, at the same times
  audio 1: 47 blocks decode to the same samples, at the same times
  tried copy: Could not find tag for codec prores in stream #0, codec not currently supported in container
  tried video as x265 at top quality: 3.2 MB
```

## Two promises

| | Pixels | How much smaller |
| --- | --- | --- |
| **default** | change, but no frame may be further than 40 dB (PSNR) from its original. The test videos came out at 42 to 53 dB on average. | It aims for a fifth of the size, and takes better quality if that is reached anyway. |
| `--exact` | do not change at all. Sound neither. | Little: only what the container, filling and still pictures waste. |

40 dB is where [studies](https://arxiv.org/pdf/1708.06417) call video visually lossless. It is no proof that nobody can see a
difference, so keep originals you want to edit again. An original is never changed, and no file is ever replaced.

Both compare when every frame is shown, the length, size, rotation, colours and HDR data, all sound sample by sample, languages,
chapters and tags. If something would get lost, there is no result, and it says why. `--drop-extras` allows losing tracks and
tags that MP4 has no place for.

## What works

| Source | |
| --- | --- |
| H.264 with 8 bits, VP9, MPEG-4 and others in MOV, MP4, MKV, WebM, AVI, MPEG-TS | becomes H.264, which plays everywhere |
| HEVC, 10 bits, HDR10, ProRes, 4:2:2 and 4:4:4 | becomes HEVC with the same bits and colours |
| Frames at uneven times, rotated video, several languages, chapters, time codes | stay as they are |
| Sound that is not compressed | becomes ALAC, without losing a sample. Compressed sound is copied. |
| Video that is already small | no new file |
| Transparency, interlaced video, Dolby Vision, 3D | no new file, since something would get lost |
| Damaged files | refused, with what FFmpeg says |

The last packet of Opus sound can last some milliseconds longer in an MP4, which the result then says. `--exact` refuses that.

## How it works

1. The video is cut at key frames into pieces of 4 to 10 seconds. There are three threads for each encoder, and as many
   encoders as keep all processors busy. That takes about a tenth less time than one x264 with all threads.
2. A few pieces from all over the video come first. They tell which quality reaches the goal, and in most cases they are already
   part of the result. If the video would not get smaller, this is where it ends.
3. While a piece is encoded, FFmpeg also decodes what comes out and compares every frame with the one it was made from. So the
   original is decoded once, not twice. If a frame is too far off, its piece is encoded again, better. FFmpeg can do that from
   version 7 on; with an older one, the finished file is decoded and compared instead.
4. The pieces are joined by writing the tables of the MP4 anew, with the times of the original. Nothing is rounded. Then the file has
   to hold the same packets as the pieces, and the first frame of each piece has to look like the original there too.
5. Only then the file gets its name, in one step. If you press Ctrl-C, nothing is left behind.

The parts that decide are in `plan.amy` and start no program, so they are easy to test. `visual.amy` is the default and `exact.amy`
the other mode, `mp4.amy` reads and writes the tables, `probe.amy` and `verify.amy` compare, and `host.amy` starts programs without a
shell. The order of the steps comes from [Av1an](https://github.com/rust-av/Av1an) (pieces side by side, the largest first) and
[ab-av1](https://github.com/alexheretic/ab-av1) (samples decide the quality); here the samples are not thrown away.

FFmpeg up to 8.1 shows noise if an H.264 stream turns lossless in the middle, although Apple's decoder is right: it does not
choose its order of coefficients again. `--exact` works around that, see `apart` in `plan.amy`.

## Options

`--exact`, `--max` (HEVC, takes several times as long; good for video from a camera, no gain for recordings of a screen), `--dry-run`, `--allow-larger`, `--drop-extras`, `--decode`, `--jobs N`,
`--budget MINUTES`, `--output PATH`. It ends with 0 if every file has a result, 3 if one would not get smaller, 1 if one failed and 2 if
the command is wrong.

## Measured

`python3 apps/amyshrink/bench.py ./amyshrink [VIDEO]` makes two videos, or takes yours, and runs one tool after the other. These are hard
ones, with something new in every frame: test clips in ProRes and HDR got 85 % and 84 % smaller. The closer to the original, the
larger, so compare sizes only where the quality is alike.

| 1080p, scrolls and stands still, 44.6 MB | Smaller by | PSNR, average / worst | VMAF, average / worst |
| --- | ---: | ---: | ---: |
| **AmyShrink** | 53.8 % | 45.9 / 44.2 dB | 95.8 / 94.2 |
| AmyShrink --max | 53.6 % | 46.4 / 44.5 dB | 95.8 / 94.1 |
| AmyShrink --exact, FFmpeg copied | 0.0 % | the same | the same |
| x264 slow, CRF 14 | 31.3 % | 51.5 / 49.3 dB | 97.8 / 96.4 |
| x264, as FFmpeg sets it | 72.2 % | 42.5 / 40.6 dB | 94.0 / 91.8 |
| x265, as FFmpeg sets it | 81.0 % | 40.7 / 38.7 dB | 91.1 / 87.6 |

| 720p, moves with noise, 29.0 MB | Smaller by | PSNR, average / worst | VMAF, average / worst |
| --- | ---: | ---: | ---: |
| **AmyShrink** | 60.5 % | 42.4 / 40.2 dB | 94.3 / 92.4 |
| AmyShrink --max | 75.2 % | 42.8 / 40.5 dB | 95.9 / 94.3 |
| AmyShrink --exact, FFmpeg copied | 0.0 % | the same | the same |
| x264 slow, CRF 14 | 37.7 % | 46.1 / 43.9 dB | 97.9 / 96.5 |
| x264, as FFmpeg sets it | 86.2 % | 39.6 / 37.5 dB | 90.5 / 88.3 |
| x265, as FFmpeg sets it | 94.0 % | 36.0 / 33.6 dB | 82.7 / 77.8 |

FFmpeg 8.1.4 with x264 and x265 on Linux x86-64. The times are not here, because that computer was busy with other work.

A real recording, 3456x2234, 64 seconds, 231.3 MB, on an M1 Max with FFmpeg 8.1. AmyShrink compares every frame in
this time; the others do not check anything.

| | Size | Time | Processor time | PSNR, average / worst | VMAF, average / worst |
| --- | ---: | ---: | ---: | ---: | ---: |
| **AmyShrink** | 35.5 MB | 32.3 s | 223 s | 53.7 / 51.5 dB | 100.0 / 100.0 |
| x264 with the same settings | 35.0 MB | 25.8 s | 168 s | 54.3 / 51.9 dB | 100.0 / 100.0 |
| Apple's video chip, HEVC, quality 80 | 39.2 MB | 34.0 s | 41 s | 52.2 / 51.0 dB | 100.0 / 99.9 |
| Apple's video chip, HEVC, quality 65 | 15.2 MB | 34.0 s | 41 s | 47.1 / 46.0 dB | 97.8 / 96.9 |
| x264, as FFmpeg sets it | 14.7 MB | 46.0 s | 276 s | 49.9 / 47.0 dB | 99.7 / 98.7 |
| x265, as FFmpeg sets it | 7.7 MB | 150.4 s | 826 s | 45.7 / 43.3 dB | 97.4 / 96.3 |
| FFmpeg, copied | 231.3 MB | 0.1 s | 0 s | the same | the same |

One run each, and AmyShrink on a busier computer than the others. PSNR of every sixth frame and VMAF of every thirtieth.

**Why not much faster?** Decoding this video alone takes 11.1 s with all processors, and Amy's own code 0.09 s. So even an encoder
that takes no time would make it three times as fast, not a hundred times. Only copying takes milliseconds, and that saves nothing.

A calmer recording, 3456x2234, 31 seconds, 63.9 MB, on the same computer while it was busy. The first three ran twice in turns:

| | Size | Time | Processor time | PSNR, average / worst | VMAF, average / worst |
| --- | ---: | ---: | ---: | ---: | ---: |
| **AmyShrink** | 9.1 MB | 23.8 and 21.8 s | 103 s | 53.6 / 50.3 dB | 99.9 / 99.2 |
| x264 with the same settings | 6.7 MB | 20.3 and 22.4 s | 76 s | 54.9 / 50.3 dB | 99.9 / 99.2 |
| Apple's video chip, HEVC, quality 80, speed first | 8.2 MB | 9.2 and 9.3 s | 21 s | 48.8 / 48.0 dB | 99.4 / 99.0 |
| x264, as FFmpeg sets it | 5.2 MB | 25.5 s | 129 s | 49.5 / 45.4 dB | 99.5 / 97.1 |
| x265, as FFmpeg sets it | 2.8 MB | 111.1 s | 397 s | 44.9 / 41.4 dB | 97.4 / 94.5 |
| avconvert, HEVC, highest quality | 60.8 MB | 18.1 s | | 58.9 / 47.4 dB | 99.9 / 96.9 |

Here the pieces cost more than they bring: 4.2 of the 9.1 MB are the seven frames with which they begin, where one x264 needs three.

What Amy's own code needs, from `amy profile run --collect memory`: 13.0 MB of memory for an hour of video with 108,000 frames.
Nearly all processor time is spent in FFmpeg.
