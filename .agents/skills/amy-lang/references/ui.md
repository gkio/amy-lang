# Windows: `"ui"`

```ts
import { button, row, text, window } from "ui"

let count = 0
try window("Counter") {
  text(`Count: ${count}`)
  row {
    if (button("Add one")) count++
    if (button("Reset")) count = 0
  }
}
```

**The body runs again whenever something happened**, and says what the window shows now. So keep the state in variables
outside of it, change them where a control returns `true`, and never store controls. While nothing happens, nothing runs.
`window` returns when the window is closed. macOS opens windows, and `amy build --wasm` puts them into a page;
Linux does not yet, but `Screen` works there. In a page there is one window, no `tray`, and no frame: see "Programs for the web" in SPEC.md.

## What there is

**What it says and what it changes come first, everything else goes by name into a look, and what is inside follows in `{ }`.** Look and
`{ }` can be left out. A look is a `Style`, or a text, which is its class: `text("Saved", "quiet")`. There is only this way to write it:

```ts
import { block, button, css, input, row, slider, text, window } from "ui"

struct State { name: string = "", tab: i64 = 0, volume: f64 = 0.5 }
const state: State = {}
const TABS = ["Sound", "Name"]
try window("Settings") {
  css(".tab:checked { color: var(--accent) } .line { height: 1px; background: var(--border) }")
  row("tabs") {
    for (let i = 0; i < TABS.length; i++) if (button(TABS[i], { class: "tab", chosen: i == state.tab })) state.tab = i
  }
  block("line")
  if (state.tab == 0) slider("Volume", mut state.volume, { step: 0.05, width: 200 })
  else input(mut state.name, "Your name", { width: 200 })
}
```

| | |
| --- | --- |
| `window(title, options) { }` | fails if there is no graphics processor, or with what the body throws. `WindowOptions`: `{ width: 480, height: 0, bar: true, fits: false, clear: false, minWidth: 200, minHeight: 100 }`; height 0 is as high as its content when it opens, and with `fits` it stays so: it grows and shrinks with it, up to the height of the screen, where a `scroll()` or `overflow: auto` in it begins to scroll. Without `bar`, the content goes up to the upper edge: leave 78 points for the buttons of the window, the rest of the first 38 pulls it |
| `tray(title, open => sign, options)` | a program in the menu bar instead, see [below](#in-the-menu-bar) |
| `closeWindow()`, `graphics()` | closes it from the body; what draws it: `"Metal, Apple M4 Pro"` |
| `smooth(goal, pace = 20.0): f64` | a number on its way to `goal`, see [below](#what-moves) |
| `fold(open, look) { }` | a part that opens and closes, as high as what is in it, see [below](#what-moves) |
| `animate()` | runs the body again for the next picture of the screen; say it as long as something moves |
| `wake()` | runs it again too, and is the only one that any thread can call: when a task has something new to show |
| `changed(Change.Power): bool` | whether the system said that the battery or its plug changed, and `true` at first: `if (changed(Change.Power)) battery = read()`. Also `Change.Network` and `Change.Disks`. The body runs again by itself then, also while a panel is away. In tests, `screen.change(Change.Power)` |
| `block(look) { }`, `row(look) { }` | things below each other, or beside each other; a row that is full goes on below |
| `scroll(look) { }` | a block that takes the height that is left and scrolls. The window itself does so as well |
| `popup(look, () => { })` | a menu, a question or whatever else lies over the window for a while. It is there while the body describes it, and returns true when it wants to close: `if (open && popup(null, () => { if (button("Quit")) closeWindow() })) open = false`. With `null`, it is a menu below the `block` around it and its button |
| `key(value) { }` | what is in it belongs to `value`: use it for each item of a list that can change. It then also glides to its new place |
| `text(content)`, `heading(content)`, `separator()`, `space()` | `space` takes the room that is left |
| `button(label): bool` | `true` once for each press. With `chosen: true` in its look, it is the picked one of several |
| `checkbox(label, mut on)`, `radio(label, mut value, choice)` | return whether they changed the value just now |
| `slider(label, mut value, { from: 0, to: 1, step: 0 })` | the value is an `f64`, and with `step` only every such number. Higher than wide, it goes from the bottom to the top |
| `input(mut text, hint = "", { lines: 1 }): bool` | a line of text, or several. `true` after each letter that changed it, not for Enter: for that, ask `shortcut("enter")` in the line after it |
| `list(count, height, index => { }, look, moving, name, seen)` | any number of rows, each `height` high; only those that can be seen are described. While a folder opens or closes, pass a `Moving`, `{ from, to, share }`: of these rows, `share` is there (take it from `smooth`), and those below move along. Keep the rows until it is 0. With `name`, such as `index => files[index].name`, letters find rows. When `seen` changes, it scrolls to that row: for arrow keys that choose while the keyboard is in an input |
| `option(label, chosen) { }` | something to choose, with anything in it; `true` once when it was. The arrow keys go to the next one |
| `splitter(label, mut size, from, to, back = false)` | a line to pull between two parts; `size` is that of the part before it, or after it with `back` |
| `image(picture, label)` | an `Image`: `new Image(width, height)`, then `picture.set(points)` as often as you like, 4 bytes each: blue, green, red, opacity; `take(surface, release)` shows a CVPixelBuffer of macOS without a copy |
| `canvas(pen => { }, look, label)` | a place to draw on, see [below](#drawing) |
| `shortcut("main+shift+z", repeats = true): bool` | `true` once if no control had a use for the key, see [Shortcuts](#shortcuts) |
| `keyLabel(keys)`, `hints()`, `waitingKeys()`, `recordKeys()`, `areKeys(keys)` | the rest for shortcuts, see there |
| `look(theme)`, `themed(theme) { }`, `theme()` | the look of the whole window or of a part, and the one that is valid here |
| `light()`, `dark()`, `highContrast(isDark)` | each returns a `Theme`: change its fields. Without `look`, a window looks as the system does |
| `mix(a, b, share)`, `fade(color, opacity)` | colors are numbers: `0x3b82f6` |

```ts
import { Align, Style, block, row, space, text, theme } from "ui"

function card(title: string, body: () => void) {
  block({ padding: 16, gap: 10, background: theme().surface, border: theme().border, radius: 10 }) {
    row({ align: Align.Center }) { text(title, { bold: true }); space(); text("more", { size: 12, color: theme().muted }) }
    body()
  }
}
```

A `Style` has `padding`, `paddingX`, `paddingY`, `gap`, `width`, `height`, `minWidth`, `minHeight`, `grow`, `align` (`Align`: `Auto`,
`Start`, `Center`, `End`, `Stretch`), `justify` (`Justify`: `Start`, `Center`, `End`, `Between`), `wrap`, `scroll`, `background`, `hover`,
`pressed`, `border`, `borderWidth`, `radius`, `shadow`, `color`, `size`, `bold`, `mono`, `disabled`, `chosen`, `pointer`, `autofocus`, which gives
something the keyboard when it appears, `waits`, and `keys`, which do the same as a click. The ones about text also hold for everything inside. Sizes are in points, which are as large on every screen.

```ts
import { input, key, list, option, text } from "ui"

struct Files { names: string[], search: string = "", chosen: string = "" }

function files(state: Files) {
  input(mut state.search, "Search")
  const found = state.names.filter(name => name.includes(state.search))
  list(found.length, 28, index => {
    const name = found[index]
    // With `key`, a row is known by its name, wherever the search puts it.
    key(name) { if (option(name, name == state.chosen, () => text(name))) state.chosen = name }
  })
}
```

## Style sheets

`css` takes real CSS. Say it in the body, as long as its rules should count; the text is read only once.

```ts
import { block, button, css, text, window } from "ui"

try window("Cards") {
  css(`
    .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 12px }
    .card { padding: 16px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface) }
    .card:hover { background: var(--field) }
    .card > button { margin-left: auto }
    @media (max-width: 400px) { .card { padding: 8px } }
  `)
  block("cards") {
    for (let i = 0; i < 6; i++) block("card") { text(`Card ${i}`); button("Open") }
  }
}
```

- A `Style` has `class` (`"card wide"`), `id`, and `css` for declarations of its own. Every sheet and `css` need at least one call
  of `css()` in the window: programs without it do not contain any of this.
- The functions are the types: `window`, `block` (also for `scroll`), `row`, `text`, `heading`, `button`, `checkbox`, `radio`, `slider`,
  `input`, `canvas`, `list`, `option`, `separator`. Common names of HTML work too: `body`, `div`, `span`, `h1`, `p`, `li`, `hr`.
- What counts, from the weakest: what a control looks like anyway, rules, `Style.css`, the other fields of the `Style`, `!important`.
- The theme is in `var(--background)`, `--surface`, `--field`, `--text`, `--muted`, `--accent`, `--on-accent`, `--border`, `--focus`,
  `--size`, `--gap`, `--margin`, `--padding`, `--padding-y`, `--radius`, `--border-width`. A rule that sets one of the colors changes
  the controls below it.
- A `block` or `row` for which a rule says `display` is laid out as a browser does it: `display: flex` alone is a row without a gap that
  does not go on below.
- Mistakes are said once, with the line: ``css: line 3: there is no property `colour`; did you mean `color`?``

| | |
| --- | --- |
| Selectors | all combinators and attributes for `id` and `class`; `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:disabled`, `:checked`, `:root`, `:empty`, `:first-child` ... `:nth-last-of-type(2n+1 of .a)`, `:is()`, `:where()`, `:not()`, `:has()`; nesting with `&` |
| At-rules | `@media`, `@container`, `@supports`, `@layer`, `@keyframes` |
| Layout | `block`, `flex`, `grid`, `contents`, `none`; `position` with `sticky` and `fixed`; `position-try-fallbacks: flip-block` for a menu below its button: without room it goes above, and with `overflow: auto` it scrolls if neither side has enough; margins that collapse, `aspect-ratio`, `min-content` ..., `calc()`, `min()`, `max()`, `clamp()`, `order`, `z-index`, `overflow` |
| Look | gradients of all kinds, several backgrounds, their places and sizes; every border style, also different on each side; round corners with two radii; several shadows, also `inset`; outlines, `opacity`, `transform`, `translate`, `rotate`, `scale`; `overflow: hidden` with round corners; `accent-color`, `caret-color`, `cursor` |
| Text | `font-family`, `font-size`, `font-weight`, `font-style`, `letter-spacing`, `line-height`, `text-transform`, `text-align`, `white-space`, `text-overflow`, `line-clamp`, `text-shadow`, `text-decoration` with its style, thickness and offset |
| Motion | `transition` and `animation` with all their parts, `cubic-bezier()`, `steps()`, `linear()`; nothing moves if the system asks for less motion |
| Values | all units but those of containers (`cqw`), all color spaces, `color-mix()`, `light-dark()`, relative colors, `var()` with a fallback, `inherit`, `initial`, `unset`, `revert` |
| Read, but without effect yet | `filter`, `backdrop-filter`; `opacity` counts for each thing in a box, not for all of it at once |
| Not there | floats, tables, columns, `::before` and other generated content, `writing-mode`, scrolling sideways; each text is a box of its own, so nothing flows around it |

## Drawing

A `canvas` draws whatever it likes, and decides itself what a press or a drag means. It is as wide as there is room, and 150
high unless the style says something else.

```ts
import { Pen, Pointer, canvas, theme } from "ui"

struct Clip { from: f64, length: f64, grip: f64 = 0.0 }

function track(clip: Clip) {
  canvas((pen: Pen) => {
    const over = pen.x >= clip.from && pen.x < clip.from + clip.length
    if (over || pen.held) pen.look(Pointer.Hand)
    if (pen.pressed) clip.grip = pen.x - clip.from
    if (pen.held && pen.moved) clip.from = pen.x - clip.grip
    pen.box(clip.from, 4, clip.length, 40, { color: theme().accent, radius: 6 })
    pen.text("Clip", clip.from + 8.0, 14, { color: theme().onAccent, size: 12 })
    if (pen.part("Clip", clip.from, 4, clip.length, 40)) print("pressed with the keyboard, or by a screen reader")
  }, { height: 48 }, "Track")
}
```

- **What happened** is only `true` in one pass: `pressed`, `moved`, `released`. `held` stays `true` from the press until the
  release, also outside of the canvas. `x`, `y`, `over`, `button`, `clicks`, `shift`, `alt`, `main`, `wheelX`, `wheelY`, and `zoom`
  for two fingers. `width` and `height` are its size.
- **To draw**: `box`, `line`, `curve`, `text`, `image(picture, x, y, width, height, radius, opacity, part)` where `part` is
  a `Place` from 0 to 1, `turned(pose, pen => { })` for things that are turned or scaled, where a `Pose` is
  `{ x, y, scaleX, scaleY, angle, skewX, skewY, aboutX, aboutY }` and the pointer inside is turned back, `clip(x, y, width, height, pen => { })` for
  a part of it, `widthOf(text, paint)`. A `Paint` has `color`, `border`, `thick`, `radius`, `size`, `bold`, `mono`.
- **A graph is one `curve`**, not a line for each piece: `pen.curve(heights, x, width, look)` takes the places of the line, counted
  from the top and evenly apart. A `Curve` has the `color` and `thick` of the line, the `fill` between it and `base`, another one `below`
  the base, `left` for how much of the fill is still there at the base (0 to 1), and `ends` for how wide both ends fade.
  `pen.between(heights, bases, x, width, look)` fills what is between two lines. All of it is one box for the graphics processor and
  4 bytes for each height; one for every second point of the width looks as good as one for each.
- **Name its parts** with `part(label, x, y, width, height, chosen)`: Tab goes to them, and screen readers and tests find them.
  What the pointer does there is still up to you.
- **A slider with a look of its own**: `pen.slider(label, mut value, from, to, step, x, y, width, height)` does everything that `slider`
  does, also for the pointer, and draws nothing. Do not write the dragging yourself.
- **Knobs and faders as in sound programs**: `pen.dial(label, mut value, from, to, step, normal, x, y, width, height, reach)` goes up and
  down with the pointer from wherever it was, `reach` points for all of it, a tenth as fast with the Shift key. A double click
  brings back `normal`, and the wheel and the arrow keys go by `step`. It draws nothing either.
- **A canvas takes the wheel** from the block that scrolls around it. If it has no use for it, say `pen.passWheel()` at its end.
- **To type into a canvas**, `pen.writes(label, line, from, to, x, y, height)` returns a `Writing`. Its `typed` is a `Typed[]`: letters
  and keys in their order, also from the clipboard and from input methods. `line` is the text around the cursor, `from` and `to` what is
  chosen in it, the rest the place of the cursor. Before each text, take away its `replaces` bytes: the letter that got an accent.
  `composing` is not written yet, and is only drawn. `copy(text)` is for the clipboard. [`apps/edit`](../../../../apps/edit) is an editor made so.
- Draw only what can be seen: compare with `pen.width` before you draw a thousand things.
- `Pointer`: `Auto`, `Arrow`, `Hand`, `Text`, `Cross`, `Sideways`, `UpDown`; for controls, it is in a `Style`, or `cursor` in a sheet. With `Auto`, it
  is a hand over whatever can be pressed or pulled, also over a `part`, `slider` or `dial` of a canvas, a line over an input, and an arrow
  over the rest and what is disabled. So only say it for something else.

## What controls do by themselves

They behave as in [UI SDK](https://ui-sdk.dev/docs), whatever a style makes of their look:

| | |
| --- | --- |
| `button` | Space when it is let go, Enter at once. Leaving it before letting go is no press |
| `checkbox` | Space. Enter is left to `shortcut("enter")`, as in a form |
| `radio` | those that change the same variable are one group. Tab goes to the chosen one, or the first. The arrow keys choose the next one, and after the last comes the first |
| `option` | the same for those in one block, but it stops at the ends. Options below each other know Up and Down, those beside each other Left and Right; the other two keys are left to `shortcut`. Home and End go to the ends, also in a `list` of a million. Letters go to the next one that begins with them, whatever is large or small: within half a second they are one word, and the same letter again goes on. Rows of a `list` need its `name` for that; a `popup` does it with its buttons. With `waits: true`, arrows only go to it, and Space, Enter or a press chooses: for rows that open something |
| `input` | all keys that text has elsewhere on the computer, as macOS says them (also Control with A, E, K, Y), the menu "Edit" and the one of the right button. Two clicks choose a word, three a line, and pulling goes on so. With several lines, up and down go by the lines that can be seen, it scrolls if a style gives it a `height` and grows if not, and Enter with `main` is left to `shortcut("main+enter")`. With one line, up and down go to its ends unless a `shortcut` took them |
| `slider`, `splitter` | arrow keys one step (1 % without `step`, 16 points for a `splitter`), with Shift or the page keys ten, Home and End. A press goes there; a knob or line that is taken beside its middle does not jump; Escape puts it back. An arrow moves the line of a `splitter` to where it points. The last value of a slider is the highest one on its `step` |
| what scrolls | a press beside the thumb of the bar goes one page there, with Option right to that place, and Escape while pulling puts it back. One movement of the wheel stays with the block where it began. Up, Down, the page keys, Home, End, and Space while nothing has the keyboard, scroll too if no control and no `shortcut` wants them: what is around the keyboard, or else under the pointer, or else the largest part |
| `popup` | a press beside it closes it and does nothing else, also on the button that opened it; Escape closes only the one on top. Opened with a key, the first control in it gets the keyboard, or the one that is `chosen`; up, down and Tab go round, Home and End to the ends. All shortcuts of the page wait, so ask for those that should still work in it. Closed, the keyboard is back where it was. **Do not build this with a block over the window and `shortcut("escape")`**: three apps did, and in none could the keyboard get into the menu |

`disabled` in a style takes all of it away, and for a block that of all controls in it. Only the keyboard stays with a button that is disabled
after it was pressed, so that a "Save" that is busy has it again when it is done.

- **What is on top takes the press**, also if it does nothing with it: a panel over a button, or a disabled button in a row. What only decorates
  needs `pointer-events: none`.
- **The keyboard is not lost with what had it**: a list gives it to the row that takes the place, and a `fold` that closes to the control before it,
  which is mostly the button that closed it.

## Shortcuts

```ts
import { button, hints, keyLabel, shortcut, text, window } from "ui"

let saved = 0
try window("Notes") {
  if (shortcut("main+k main+s")) saved += 1                  // one after the other
  if (shortcut("escape")) saved = 0
  if (button("Save", { keys: "main+s" })) saved += 1         // the same as a click
  if (hints()) text(keyLabel("main+s"))                      // ⌘S, or Ctrl+S
}
```

- `main` is the command key of macOS and the control key elsewhere; also `shift+`, `alt+` and `control+`, in any order. Then a letter,
  digit or sign as the keyboard says it, `f1` to `f24`, or `enter`, `space`, `tab`, `escape`, `backspace`, `delete`, `left`, `right`, `up`,
  `down`, `home`, `end`, `pageup`, `pagedown`. What is held has to be exactly that. Signs do not say Shift: `?`, not `shift+/`.
- Letters are found on Greek and Russian keyboards, and digits on French ones.
- **What has a use for a key gets it first**: letters go to an input, Space to the button with the focus. Shortcuts with `main` work while
  somebody types.
- **If several want the same keys**, the one in the block that has the keyboard gets them, or else the last one of the body. So a dialog that
  comes last and asks for `escape` has it, and nothing else has to be switched off.
- **⌘W, ⌘M and the others of the menu** close or minimize the window only if no `shortcut` wants them. So a program with tabs asks for
  `main+w`, and does not ask when none is left.
- For something that is switched on and off, write `shortcut("main+b", false)`: it does not repeat, so nothing flickers while the key is held.
- While the second key of a sequence is waited for, for five seconds, `waitingKeys()` is `"main+k"`. Show that somewhere.
- People choose their own keys: while the body calls `recordKeys()`, nothing else gets a key, and it returns what was pressed, such as
  `"main+shift+k"`. Keep that text and give it to `shortcut`. If it comes from a file, ask `areKeys` first: wrong names stop the program.
- In tests, `screen.keys("main+k main+s")` presses them, and `screen.hold(true)` holds the main key.

200 shortcuts need 0.2 µs in a pass, and 5 µs when a key is pressed (`M1 Max`, `Screen`).

## What moves

Most of it moves by itself, a little and quickly. Do not build this again:

- What is in a `key` comes in softly, and glides to its new place when others come, go or are sorted. The pointer and `print(screen)`
  know at once where it ends up. What is there when the window opens does not come in, and neither do rows that are scrolled to.
- Buttons give way, ticks are drawn, dots grow, the knob of a slider glides after a key, and the ring of the keyboard closes in.

What opens and closes goes into a `fold`. It finds out by itself how high its content is, so never write a height for it. The gap next to
it comes along, and while it is closed its body does not run. With `fits`, the window grows with it:

```ts
import { checkbox, fold, text, window } from "ui"

let open = false
try window("Panel", { fits: true }) {
  checkbox("More", mut open)
  fold(open) { text("It opens, and turns around in the middle if asked to.") }
}
```

For everything else there is `smooth(goal)`. It keeps the number between two pictures, runs the body again until it is there, and turns
around without a jump: `block({ width: smooth(open ? 240 : 0), css: "overflow: hidden" }) { }`.

With a sheet, `transition` and `@keyframes` work as in a browser; an item with one of its own only glides. `Spring` and
`chase(mut spring, goal, seconds, pace, calm)` are for drawing on a canvas, with `animate()`; a `calm` below 1 goes too far at first.
**Nothing moves if the system is set to reduced motion, or with `fades: 0` in the theme.** A `Screen` stands still until `wait(seconds)`.

## In the menu bar

`tray` puts a program into the menu bar of macOS, without a place in the Dock. The body returns the `Sign` that stands there: a text, small
bars from 0 to 1, or both. A click on it brings a panel down, and the next one elsewhere, or Escape, puts it away. `open` says whether to
describe what is in the panel.

```ts
import { Sign, button, closeWindow, text, tray } from "ui"

let count = 0
try tray("Counter", open => {
  if (open) {
    text(`Count: ${count}`)
    if (button("Add one")) count++
    if (button("Quit")) closeWindow()
  }
  return { text: `${count}`, bars: [0.2, 0.9] } as Sign
}, { width: 260 })
```

The panel is as high as what is in it, also when that changes, unless `height` is given. While it is away, the body only runs after `wake()`,
and its pictures take no memory. So the thread that finds something out should ask for less then as well: `apps/stats` keeps `open` next
to the numbers in a `Mutex`, and wakes its thread through a pipe when it becomes true. Never hold the `Mutex` while asking the system.

- Whoever asks for `shortcut("escape")` in the body gets it first. So a menu in the panel closes before the panel does.
- There is no button to end the program unless you make one: `closeWindow()`.
- `apps/stats/apple.amy` shows how to call AppKit for a symbol, an icon, a setting that stays, and opening an address.

## What often goes wrong

- **A window has no fixed size.** Somebody pulls it, so nothing may count on a width: let parts share what there is (`grow`, `flex: 1 1 0`,
  `min-width: 0`), give the one that can get long `overflow: auto`, and say with `minWidth` where it stops making sense. Check with
  `screen.resize` at the smallest size and at a large one. The background of `window { }` is seen wherever nothing else is.
- **A control is known by its place in the source**, the blocks around it, and its number if the place is used several
  times. Two calls on different lines are two controls. In a list that can change its order, wrap items in `key(item.id) { }`.
- After `button` returned `true`, the body runs once more at once, so text above the button is right as well.
- A function that shows a part of the window is a plain function. It takes state as a parameter and changes its fields.
- `text`, `button` and the others stop the program outside of a window.

## Fast, and without memory that only grows

The body runs for every key and every picture, so whatever it does happens 120 times a second. A picture has 8 ms, and a body that takes
0.1 ms is a good one. An editor made these mistakes, and each of them froze it or made it grow:

| Looks harmless | What happens | Instead |
| --- | --- | --- |
| going through all of a file, a list or the cursors in the body | with 100 MB, each picture takes seconds | read only what can be seen: `list`, or in a canvas the lines from `scroll / height` on. Find the first one by halving, not by looking at each |
| computing something again that is still the same, such as a small picture of the whole text | three quarters of all work | keep it with a number that counts the changes, and compute it when that is another one |
| a place or a length that was read before a key changed the text | an index behind the end, or a loop that waits for text that is not there: the window freezes | after a change, `return` from the canvas. The body runs again before anybody sees it |
| asking for "line 5,000" or "the line of byte 70,000" for each line or cursor | grows with the square: 37 s for what takes 0.3 s | keep the last place and go on from there |
| `while (at < end)` around something that may not get any further | the window freezes | make sure that each round goes on, and cut `end` to what there is |
| doing slow work in the body: files, searching a folder | the window stands still meanwhile | `group.thread`, a `Mutex` for the result, then `wake()` |
| asking every few seconds whether something changed | it is seen late, and costs something all day | `changed` for what the system says by itself, and `wake()` from the thread that knows it. A timer is only right for what is counted and never announced, such as the load, traffic or free memory: ask once per second while somebody looks, and rarely otherwise |
| asking again and again until something is over | the same | sleep until it is: a `Mutex` with a semaphore or a pipe, and one end of the patience, as `rest` in `apps/equalizer/keeper.amy` |
| a picture that is swapped for another one of its kind | the symbols of macOS have different heights, so a battery that is plugged in jumps by 2 points | room of a fixed size around it, with `align-items: center`. A test compares the places before and after |
| keeping what is not saved until the window closes | a crash loses it | write it to a file every few seconds |

**Before you call a program done**, look for both with a `Screen`, without a window. For memory, do the same thing 1,000 and 4,000 times:

```sh
amy profile run --collect memory steps.amy -- move 1000        # then the same with 4000
amy profile diff steps-1 steps-2                               # `peak_live_bytes` has to stay the same
amy profile show latest --focus F4                             # the finding `retention` says which line keeps it
```

Try each kind of step on its own: typing, moving, scrolling, opening and closing. In the editor only one of six kept memory, and it was the
library that did. For time, take the largest input that somebody could open, such as 100 MB, and one line of 10 MB, do each thing once and print
those that take longer than 8 ms. Then write a test for what you found: `t.within({ allocations: 0, copies: 0 }, () => step())` stays true
forever, a measured time does not.

If a window is frozen right now, do not close it: `sample PID` on macOS says in which function it hangs. If its memory stands still
and one processor is busy, it is a loop and no leak.

## Tests need no screen

```ts
import { test } from "test"
import { Key, Screen, button, text } from "ui"

struct State { count: i64 = 0 }
function counter(state: State) { text(`Count: ${state.count}`); if (button("Add one")) state.count++ }

test("counts", t => {
  let state: State = {}
  let screen = new Screen(300, 200)
  screen.show(() => counter(state))
  screen.click("Add one")          // happens with the next `show`
  screen.type(Key.Tab)
  screen.type(Key.Enter)
  screen.show(() => counter(state))
  t.ok(screen.has("Count: 2"))
})
```

`print(screen)` shows everything in it with its place. `click(label, which = 0)`, `type(key, shift, main, word, text)` where `main` is
the command key of macOS, `write(text)`, `compose(text, at)`, `moveTo(x, y)`, `press(clicks)`, `release()`, `turnWheel(by)`, `pinch(by)`,
`resize(width, height)`, `fits(most)` for a window with `fits`, then `height()`; `has(label)`, `place(label)` returns a `Place`, `focused()`, `cursor()`, `pointer()`, `copied()`, `passes()`, `boxes()`, `layouts()`, `repaints()` for pictures made out of the last one; `carryOn()` goes on with what a sheet moves without the body, and is false if `show` is needed. Letters have
the same width everywhere. For letters as in a window, and for many photos one after another, call `real()`
first. `photo(scale)` draws with the fonts and the graphics processor of the computer and returns a
`Photo`: `width`, `height`, `points` with blue, green, red and opacity, and `gpu`. Nothing moves by itself in a test: transitions are at their
end at once. After a first `wait(0.0)`, time goes on only with `wait(seconds)`, and the next `show` is that much later.

With `AMY_UI_BACKGROUND=1`, windows do not take the keyboard, for scripts that open them, and the panel of a `tray` opens by itself.
Its sign is drawn by another process, so only the accessibility interface can press it: `AXExtrasMenuBar`, then `AXPress`.
