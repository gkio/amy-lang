# Amy Equalizer

An equalizer for everything that a Mac plays, in 2,800 lines of Amy: volume, balance, one fader for each program that plays
something, and three ways to change the sound. Basic has three sliders, Advanced ten fixed bands, and Expert a curve in which up
to 32 bands are pulled around. It needs macOS 14.2.

```sh
amy build examples/equalizer/main.amy -o equalizer
./equalizer --demo       # made-up programs and a made-up sound that nobody hears
./equalizer              # the real ones
```

Nothing is taken before the switch at the top is on. macOS then asks once whether the program may record the sound of others.
Started from a terminal, it is the terminal that gets this permission. If only silence comes for 8 seconds although something
plays, the equalizer switches itself off and says so.

The volume is that of the Mac: the knob follows the keys of the keyboard, and turns it, also while the equalizer is off. Only what
`Boost` adds comes from the equalizer. A device without a volume, such as many a screen, gets all of it from there.

Pull a knob up or down, with `⇧` for small steps. A double click brings back the default, and the wheel and the arrow keys work too.
In the curve, a double click adds a band, and the wheel over a band makes it wider or narrower.

## How it is made

| | |
| --- | --- |
| `filters.amy` | the shapes of the Audio EQ Cookbook, and how much a band changes each frequency |
| `engine.amy` | filters, mixes and limits. This runs on the thread of the sound, so it never allocates, locks or waits |
| `tap.amy` | takes the sound of other programs, and gives it back changed |
| `keeper.amy`, `devices.amy` | the thread that owns the tap, and which programs and outputs there are |
| `loudness.amy` | the volume of the Mac, on a thread of its own |
| `spectrum.amy` | the Fourier transform behind the curve |
| `presets.amy`, `state.amy` | what can be set, and the file that keeps it |
| `controls.amy`, `curve.amy`, `app.amy`, `sheet.amy` | the window |

Only the last line knows that there is a window, and only `tap.amy`, `keeper.amy`, `devices.amy` and `loudness.amy` know that there is a Mac.

**The thread of the sound** gets a buffer every 10.67 ms and has to be done before the next one. New settings reach it through four
numbered slots: the window writes one that nobody reads, and then its number. A test checks that a buffer needs no allocation
and no copy, and at most one copy after a change. Coefficients move to their new values within a block, so nothing clicks.

**The Mac cannot stay silent.** The tap is private and silences a program only while somebody reads the tap
(`CATapMutedWhenTapped`), so its sound comes back when the equalizer ends, in whatever way. A test checks that the tap is
described like this. The rest is what Apple's headers promise.

## Numbers

From an M1 Max that was busy with other work, so the times are rather too high. Sound in stereo at 48,000 Hz:

| | For each frame | Of the time that 512 frames have |
| --- | --- | --- |
| 3 bands | 16 ns | 0.08 % |
| 10 bands | 34 ns | 0.16 % |
| 31 bands | 88 ns | 0.42 % |
| 10 bands, 8 programs | 40 ns | 0.19 % |

`amy run examples/equalizer/speed.amy` measures this again. Everything is 128 frames late, which is 2.7 ms, plus what the
device needs. Each shape differs from its formula by less than 0.01 dB, and without any change the sound stays the same to the last bit.

One picture of the window with moving sound takes 0.98 million instructions. It was 1.53 million as long as the
spectrum was computed for each picture, although the sound had hardly moved on. After 4,000 pictures it needs as
much memory as after 1,000.

## Known limits

- Up to 31 programs can have their own fader. The mixer shows as many as fit.
- A program gets a tap of its own when its fader is moved for the first time. The sound stops shortly while that is made.
- The output that is chosen here is only that of the equalizer, not the one of the Mac.
- An app bundle needs `NSAudioCaptureUsageDescription` in its `Info.plist`, or macOS does not ask.

## Read before writing this

The [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/) of Robert Bristow-Johnson,
[Capturing system audio with Core Audio taps](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps),
and [AudioCap](https://github.com/insidegui/AudioCap), [MacMixer](https://github.com/burghr/MacMixer) and
[Sonora](https://github.com/astralisdev/sonora), which use the same taps.
