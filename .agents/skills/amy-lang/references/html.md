# Windows with tags

```ts
let count = 0

<html width={300} height={200}>
  <title>Counter</title>
  <h1>Count: {count}</h1>
  <button onclick={count++}>Add one</button>
  <style>button { border-radius: 8px }</style>
</html>
```

**Between tags you write HTML, between `{ }` you write Amy.** Nothing is imported. An element becomes a call that adds a node to the window, so
everything in [ui.md](ui.md) holds: the body runs again after each event, state lies outside of it, and `block`, `button` and the others can be
mixed with tags. There is no browser and no JavaScript.

| | |
| --- | --- |
| `{user.name}` | shows a value; numbers and `bool` become text |
| `class="row {todo.done ? "done" : ""}"`, `class={name}` | values in attributes |
| `onclick={count++}` | runs when it is pressed, also several statements with `;`. Any element can have it, and the keyboard gets there too |
| `value={mut name}`, `checked={mut todo.done}`, `group={mut size} value={Size.Small}` | a field changes this variable. `type` is `text`, `checkbox`, `radio` or `range` |
| `{if (open) <p>Yes</p> else <p>No</p>}` | also `switch`. `&&` and `? :` choose between values, not between elements |
| `{for (mut todo of todos) <li key={todo.id}>{todo.title}</li>}` | `key` says which one it is, so that it keeps its state and glides to its new place |
| `function Card(title: string, children: () => void) { <section>{title}{children()}</section> }` | a component is a function: `<Card title="Sound"><p>…</p></Card>`. Its name starts with a capital letter |
| `<form onsubmit={add()}>` | Enter in a field, or a `<button>` without `onclick` |
| `onappear`, `onfocus`, `onblur`, `ondblclick`, `oninput` | what else can happen |

- Code after an `onclick` that ran is left out for this pass, and the window is described again. So a loop may delete the item it is at.
- Text belongs in an element. Directly in a function there is code.
- `<style>` holds for the whole window. Elements look as in a browser, and controls as in Amy.

## State and actions

State is a `let` at the top of the file. An action is a function that changes it. Whatever shows it is right again afterwards. A whole
example is `examples/ui/clips.amy`.

```ts
import { held, shortcut, tick } from "ui"

let clips = ["Sky", "Sea"]
let at = 0.0
let playing = false
let chosen = 0

function remove() { if (chosen < clips.length) clips.remove(chosen) }

function App() {
  if (playing) at += tick() * 60.0
  if (shortcut("left")) at -= 5.0
  <button shortcut="space" onclick={playing = !playing}>Play</button>
  <button shortcut="backspace" onclick={remove}>Delete</button>
  <div ondrag={at += event.dx}>{at}</div>
  {for (let i = 0; i < clips.length; i++) <p onclick={chosen = i}>{clips[i]}</p>}
}

<html width={300} height={200}><App/></html>
```

| | |
| --- | --- |
| `onpointerdown`, `ondragstart`, `ondrag`, `ondragend` | pressing and dragging. A drag begins after 3 points, and is no click |
| `event` | in the code of each of them, and of `onclick`: `x`, `y` in the element, its `width` and `height`, `dx`, `dy` since the last time, `shift`, `alt`, `main` |
| `shortcut="main+z"` | a key does the same as a click. `main` is the command key on macOS, and the control key elsewhere |
| `shortcut("left")` | the same without an element, as a question in code |
| `tick()` | the seconds since the last picture, while something plays |
| `held()` | whether something is pressed or dragged right now |

- **Undo for everything**, wherever it is changed: `if (!held() && clips != saved) { past.push(saved.clone()); saved = clips.clone() }`.
- While a loop goes through a list, a component in it cannot change that list. Give it the place, `<Strip i={i}/>`, and use `clips[i]` in there.

## Motion

As in Motion for React. Each takes CSS, or an object: `x`, `y`, `scale`, `rotate`, and every property of CSS. Numbers are pixels.

```html
{if (open) <div initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>Hello</div>}
<button while-hover={{ scale: 1.05 }} while-tap={{ scale: 0.95 }}>Press</button>
<div animate={{ x: on ? 100 : 0 }} transition={{ type: "spring", stiffness: 300, damping: 20 }}></div>
```

| | |
| --- | --- |
| `animate` | where it goes. When a value in it changes, it moves there |
| `initial` | where it comes from when it is new |
| `exit` | where it goes once nobody describes it any more. It keeps its place until it is there. No wrapper is needed |
| `while-hover`, `while-tap`, `while-focus` | on top of `animate`, as long as that is so |
| `transition` | `type: "spring"` with `stiffness`, `damping`, `mass`, or `duration` and `bounce`; or `duration`, `delay` and `ease`. Without it, a spring. In CSS: `transition: all spring(duration 0.5 bounce 0.2)` |
| `layout` | glides to its new place when others come or go. With `key` it does so anyway |

- A spring that turns around on its way keeps its speed. One that is sent to a third place starts there without speed.
- Whoever wants less motion gets none, as the system says.
- In a test nothing moves until the first `screen.wait(seconds)`.
- Several steps, as in `[0, 1, 0]`, need `@keyframes`.

## Pictures, icons and windows

- `<img src="face.png" alt="Ada" width="40" height="40">` shows a file, counted from the folder in which the program runs. Only on macOS so far; elsewhere `alt` is shown.
- `<svg viewBox="0 0 16 16"><path d="M8 2v12"/></svg>` has lines in the color of the text, from `path`, `line`, `polyline`, `polygon`, `circle` and `rect` with plain numbers. There are no filled shapes.
- `<html bar={false}>` lets the content go up to the edge. `<html clear={true}>` lets the desktop shine through softly wherever nothing has a color, only on macOS.
- While only a sheet moves something, the body runs 20 times a second. Call `animate()` in it if it draws each picture itself.

## Not there yet

`<table>`, `<select>`, numbers and dates in `<input>`, the marks of lists, `onmouseenter`, and links that open a page: `<a>` needs an
`onclick`. An attribute that nobody knows is an error, and so is `<script>`.
