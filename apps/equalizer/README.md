<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, plays an electric guitar" src="../../assets/mascot/rocker.webp" height="230">
</p>

<h1 align="center">Amy Equalizer</h1>

<p align="center">
  Every app on your Mac gets its own volume, its own equalizer and its own output.<br>
  It sits in the menu bar, and looks like the amplifier it wants to be.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#is-it-safe">Is it safe?</a> &nbsp;·&nbsp;
  <a href="#fast-enough-for-sound">Speed</a> &nbsp;·&nbsp;
  <a href="#how-it-is-made">How it is made</a>
</p>

<p align="center">
  <img alt="The window: a leather frame with a gold line around woven cloth. The panel System has sliders with brass knobs for output, boost and input. The panel Active applications lists Music, Safari, FaceTime and others, each with a volume, a level of red lamps and an output. The equalizer of Music is open: ten vertical sliders, from 32 Hz to 16 kHz, with red lamps that show how loud each band is." src="images/music.webp" width="640">
</p>

- **One row for each app:** its volume, how loud it is just now, and where it plays. Music on the headphones, a call on the speakers.
- **Ten bands for each app**, with presets such as Loudness, Speech or Small speakers.
- **One more equalizer for everything**, with three sliders, ten bands, or a curve that you pull into shape.
- **Boost** makes quiet things louder than the Mac can, and a limiter keeps them from distorting.

## Install

You need macOS 14.2 or later, and [Rust and `clang`](../../README.md#try-it). There is no finished download yet, so build it from here:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build --dmg apps/equalizer/main.amy -o AmyEqualizer.dmg
open AmyEqualizer.dmg
```

Drag **Amy Equalizer** into Applications and open it. Three bars appear in the menu bar: click them.

The first time that you change something, macOS asks whether the app may record the sound of other apps. Without that, no app can change
what another one plays. To get rid of all of it, quit the app and move it to the Trash.

> [!NOTE]
> **This is an early version.** The app is signed only for the Mac that built it, so macOS asks for the permission again after each build.
> If only silence comes for 8 seconds although something plays, it switches itself off and says what to allow.

To look around first, `--demo` shows made-up apps with a made-up sound that nobody hears, and changes nothing on your Mac:

```sh
target/release/amy run apps/equalizer/main.amy -- --demo
```

## Use

| | |
| --- | --- |
| The sliders on the right of an app | open its ten bands. The `×` closes them |
| Drag a knob | with <kbd>⇧</kbd> in small steps. The arrow keys work too, and a double click brings back the default |
| The menu with a device | says where this app plays. For **Output** and **Input**, it changes what the Mac uses |
| The lever next to **System** | switches everything on and off. Your settings stay |
| `···` | sets everything back, or quits |

**The volume is that of the Mac.** The knob follows the keys of your keyboard and turns the same volume, also while the equalizer is off. A
screen or an interface without a volume of its own gets one from here.

**Expert** shows the sound live, before and after the equalizer. Double-click the curve to add a band, pull it anywhere, and turn the wheel
over it to make it wider or narrower. There can be up to 32, with seven shapes. **Keep as a preset** saves what you made.

<p align="center">
  <img alt="Expert: a curve over a live spectrum with six colored points, and below it one strip for each band with its shape, frequency, gain and width" src="images/expert.webp" width="560">
</p>

## Is it safe?

- **Nothing is taken before you change something.** Until then, it only shows the volume and lists which apps play. Once you allowed it, the
  lamps also move while it is off: the open window then listens along, and changes nothing that you hear.
- **The sound stays on your Mac.** It goes from the app to your speakers. Nothing is saved, and the program has no code that uses the network.
- **Your Mac cannot stay silent.** macOS silences an app only while the equalizer really reads it. If that quits or crashes, the sound is
  back as before.
- **No driver, no password.** It uses the process taps that macOS has since 14.2, and installs nothing in the system.

Not possible yet: more than 31 apps with something of their own, and a delay for each app. When an app gets its first own setting while it
already plays, the sound stops for a moment. It has not been tried on an Intel Mac.

## Fast enough for sound

macOS asks for the next 512 frames every 10.7 ms. The equalizer uses this much of that time, in stereo at 48,000 Hz:

| | For each frame | Of the time there is |
| --- | ---: | ---: |
| 10 bands | 30 ns | 0.14 % |
| 10 bands, 8 apps | 37 ns | 0.18 % |
| 31 bands | 77 ns | 0.37 % |

Measured on an Apple M1 Max that was busy with other work, by `amy run apps/equalizer/speed.amy`. All sound is 2.7 ms late, plus what the
device needs. A band differs from its formula by less than 0.01 dB, and without any change the sound stays the same to the last bit.

A picture of the window needs 20 to 50 allocations, and after 1,100 pictures there is as much memory in use as after 100: 3 MB, textures included.

## How it is made

3,400 lines of [Amy](../../README.md), window and textures included. No picture of leather, cloth or brass is in there: `materials.amy` works
them out when the app starts.

| | |
| --- | --- |
| `main.amy` | the start: the sound, and a window for it |
| `app.amy`, `controls.amy`, `curve.amy`, `sheet.amy` | the window. It only knows `Sound` |
| `materials.amy`, `picture.amy` | leather, cloth and brass, and the symbols and icons that macOS draws |
| `sound.amy` | what the window may ask and change, and the only one that knows that there are threads |
| `state.amy`, `presets.amy`, `filters.amy` | what can be set, the file that keeps it, and what a band does to each frequency |
| `engine.amy`, `spectrum.amy` | filters, mixes and limits, and the Fourier transform behind the curve |
| `keeper.amy` | decides which apps go through which device, and what to do if one fails |
| `mac.amy`, `tap.amy`, `devices.amy`, `loudness.amy` | the only ones that touch the Mac |

**The thread of the sound never waits.** The engine allocates nothing and takes no lock. New settings reach it through numbered slots: the
window writes one that nobody reads, and then its number. They move there within a block, so nothing clicks.

**No test touches your Mac.** The window is drawn without a screen, and the keeper gets a made-up Mac that writes down what it was asked:

```sh
target/release/amy test apps/equalizer
```

Read before writing this: the [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/) of Robert Bristow-Johnson,
[Capturing system audio with Core Audio taps](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps),
and [AudioCap](https://github.com/insidegui/AudioCap), [MacMixer](https://github.com/burghr/MacMixer) and
[Sonora](https://github.com/astralisdev/sonora), which use the same taps.
