#!/usr/bin/env python3
"""Compares AmyShrink with FFmpeg and its encoders, one after the other: size, time, and how close every frame stays.

    python3 bench.py path/to/amyshrink [VIDEO...]

Without a video it makes two of its own. Everything it writes goes to a folder that is removed at the end.
"""
import json, os, platform, re, resource, subprocess, sys, tempfile, time

FF = ["ffmpeg", "-v", "error", "-nostdin", "-y"]
MADE = {
    # A page that scrolls, stands still and scrolls again, as in a recording of a screen, with a key frame each second.
    "screen": (["-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60,scroll=v=0.002:enable='between(mod(t,6),0,2)'"], ["-t", "12", "-b:v", "30M", "-g", "60"]),
    # Movement and noise in every frame, as from a camera in the evening.
    "camera": (["-f", "lavfi", "-i", "mandelbrot=s=1280x720:r=30:end_pts=300,noise=alls=6:allf=t"], ["-t", "6", "-b:v", "30M", "-g", "30"]),
}


def tools(program):
    x = lambda *words: lambda a, b: [*FF, "-i", a, "-map", "0", "-c:a", "copy", *words, b]
    amy = lambda *words: lambda a, b: [program, *words, "--allow-larger", a, "-o", b]
    every = {
        "FFmpeg, copied": x("-c", "copy"),
        "AmyShrink --exact": amy("--exact"),
        "**AmyShrink**": amy(),
        "AmyShrink --max": amy("--max"),
        "x264, as FFmpeg sets it": x("-c:v", "libx264"),
        "x265, as FFmpeg sets it": x("-c:v", "libx265", "-x265-params", "log-level=error"),
        "x264 slow, CRF 14": x("-c:v", "libx264", "-preset", "slow", "-crf", "14"),
    }
    if platform.system() == "Darwin":
        every["Apple's chip, HEVC, quality 65"] = x("-c:v", "hevc_videotoolbox", "-q:v", "65", "-tag:v", "hvc1")
    return every


def closeness(source, result, folder):
    """PSNR of every frame: average and worst. VMAF of every fifth: average and worst."""
    log = f"{folder}/vmaf.json"
    same = "settb=1/1000,setpts=N"
    graph = (f"[0:v:0]{same},split[a][c];[1:v:0]{same},split[b][d];[a][b]psnr=stats_file={folder}/psnr[p];"
             f"[c][d]libvmaf=n_subsample=5:n_threads={os.cpu_count() // 2}:log_fmt=json:log_path={log}[v]")
    null = ["-fps_mode", "passthrough", "-enc_time_base", "1/1000", "-f", "null", "-"]
    subprocess.run([*FF, "-i", result, "-i", source, "-filter_complex", graph, "-map", "[p]", *null, "-map", "[v]", *null], check=True)
    psnr = [min(float(x), 100.0) for x in re.findall(r"psnr_avg:(\S+)", open(f"{folder}/psnr").read())]
    vmaf = [frame["metrics"]["vmaf"] for frame in json.load(open(log))["frames"]]
    return sum(psnr) / len(psnr), min(psnr), sum(vmaf) / len(vmaf), min(vmaf)


def main():
    program, videos = os.path.abspath(sys.argv[1]), sys.argv[2:]
    with tempfile.TemporaryDirectory() as folder:
        for name, (source, words) in ({} if videos else MADE).items():
            videos.append(f"{folder}/{name}.mov")
            subprocess.run([*FF, *source, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", *words, videos[-1]], check=True)
        print(f"{platform.system()} {platform.machine()}, {os.cpu_count()} processors,", subprocess.run(["ffmpeg", "-version"], capture_output=True, text=True).stdout.split(" Copy")[0])
        for video in videos:
            before = os.path.getsize(video)
            print(f"\n{os.path.basename(video) if folder in video else 'the video'}: {before:,} bytes\n")
            print("| | Bytes | Smaller by | Time | Processor time | PSNR, average / worst | VMAF, average / worst |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
            for name, command in tools(program).items():
                result = f"{folder}/result.mp4"
                if os.path.exists(result): os.remove(result)
                used, start = resource.getrusage(resource.RUSAGE_CHILDREN), time.time()
                done = subprocess.run(command(video, result), capture_output=True, text=True)
                took, after = time.time() - start, resource.getrusage(resource.RUSAGE_CHILDREN)
                if done.returncode != 0 or not os.path.exists(result):
                    print(f"| {name} | failed: {(done.stderr or done.stdout).strip().splitlines()[-1][:80]} |||||"); continue
                cpu = after.ru_utime + after.ru_stime - used.ru_utime - used.ru_stime
                size, near = os.path.getsize(result), closeness(video, result, folder)
                print(f"| {name} | {size:,} | {100 - size * 100 / before:.1f} % | {took:.1f} s | {cpu:.0f} s | {near[0]:.1f} / {near[1]:.1f} dB | {near[2]:.1f} / {near[3]:.1f} |", flush=True)


main()
