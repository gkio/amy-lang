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
`window` returns when the window is closed. macOS opens windows; Linux does not yet, but `Screen` works there.

## What there is

`style` is the last parameter of each, and can be left out. Values that a control changes are passed with `mut`.

| | |
| --- | --- |
| `window(title, options) { }` | fails if there is no graphics processor, or with what the body throws. `WindowOptions`: `{ width: 480, height: 0 }`; 0 is as high as its content |
| `closeWindow()`, `graphics()` | closes it from the body; what draws it: `"Metal, Apple M4 Pro"` |
| `animate()` | runs the body again for the next picture of the screen; say it as long as something moves |
| `block(style) { }`, `row(style) { }` | things below each other, or beside each other; a row that is full goes on below |
| `scroll(style) { }` | a block that takes the height that is left and scrolls. The window itself does so as well |
| `key(value) { }` | what is in it belongs to `value`: use it for each item of a list that can change |
| `text(content)`, `heading(content)`, `separator()`, `space()` | `space` takes the room that is left |
| `button(label): bool` | `true` once for each press |
| `checkbox(label, mut on)`, `radio(label, mut value, choice)` | return whether they changed the value just now |
| `slider(label, mut value, from = 0.0, to = 1.0)` | the value is an `f64` |
| `input(mut text, hint = "", lines = 1)` | a line of text, or several |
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
`Start`, `Center`, `End`, `Fill`), `justify` (`Justify`: `Start`, `Center`, `End`, `Between`), `wrap`, `scroll`, `background`, `hover`,
`pressed`, `border`, `borderWidth`, `radius`, `shadow`, `color`, `size`, `bold`, `mono`, `disabled`. The last ones about text also hold
for everything inside. Sizes are in points, which are as large on every screen.

## What often goes wrong

- **A control is known by its place in the source**, the blocks around it, and its number if the place is used several
  times. Two calls on different lines are two controls. In a list that can change its order, wrap items in `key(item.id) { }`.
- After `button` returned `true`, the body runs once more at once, so text above the button is right as well.
- A function that shows a part of the window is a plain function. It takes state as a parameter and changes its fields.
- `text`, `button` and the others stop the program outside of a window.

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
the command key of macOS, `write(text)`, `compose(text, at)`, `moveTo(x, y)`, `press(clicks)`, `release()`, `turnWheel(by)`,
`resize(width, height)`; `has(label)`, `place(label)` returns a `Place`, `focused()`, `cursor()`, `copied()`, `passes()`. Letters have
the same width everywhere. `photo(scale)` draws with the fonts and the graphics processor of the computer and returns a
`Photo`: `width`, `height`, `points` with blue, green, red and opacity, and `gpu`.

With `AMY_UI_BACKGROUND=1`, windows do not take the keyboard, for scripts that open them.
