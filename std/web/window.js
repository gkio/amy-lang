// The window of a program: a canvas in a page. This is only in programs that open one, behind "host.js", which calls `connectWindow`.
//
// Here is what only a page can do: listen, draw with WebGL, measure and draw letters, and tell input methods and screen readers what
// is there. What an event means is decided in "std/ui", for all systems alike. The functions at the end of "ui/system.web.amy" get them.

// The numbers of `What` in "ui/events", and the names that a page has for `Key`, in the same order as there.
const [MOVE, DOWN, UP, LEAVE, WHEEL, ZOOM, KEY, KEY_UP, TEXT, COMPOSE, , ACTIVATE, DEACTIVATE, APPEARANCE, , WAKE, PRESS, FOCUS, , , HELD] = Array(21).keys();
const KEYS = ["", "Enter", " ", "Tab", "Escape", "Backspace", "Delete", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"];
// `Pointer` and `Role` in "ui/tree". The last role is the line of a `splitter`.
const POINTERS = ["default", "default", "pointer", "text", "crosshair", "ew-resize", "ns-resize"];
const ROLES = ["", "", "heading", "button", "checkbox", "radio", "slider", "textbox", "list", "button", "img", "group", "textbox", "separator"];
/// What signs without Shift are on the keys of an American keyboard, for browsers that do not tell what is on this one.
const SIGNS = { Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'", Backquote: "`", Comma: ",", Period: ".", Slash: "/" };

function connectWindow(page) {
  const { canvas } = page;
  const apple = /Mac|iPhone|iPad/.test(navigator.platform);
  /// The window that is open: its address, and the functions of the program that hear about it.
  let own = null;

  /// Calls one of them. If it ends the program or fails, the program that waits for its window has to know.
  const tell = (name, ...values) => {
    if (!own) return 0;
    try { return page.call(own[name], own.window, ...values); } catch (error) {
      // Before the program waits, it is on the stack itself.
      if (!page.fail) throw error;
      shut(1, error);
      return 0;
    }
  };
  /// A text for the program, which lets go of it.
  const give = text => {
    const all = encoder.encode(text);
    const at = page.room(all.length);
    page.bytes(at, all.length).set(all);
    return [at, all.length];
  };
  const lengthOf = text => encoder.encode(text).length;

  // ---- opening and closing ----

  const open = (window, tick, pointer, key, text, choose, size, told, part, parts, lost) => {
    const listening = new AbortController();
    own = { window, tick, pointer, key, text, choose, size, told, part, parts, lost, listening };
    canvas.after(layer);
    listen(listening.signal);
    measure();
    tell("told", APPEARANCE, look());
    if (!document.activeElement || document.activeElement === document.body) canvas.focus({ preventScroll: true });
    active = isActive();
    if (!active) tell("told", DEACTIVATE, 0);
  };

  /// Ends the wait of the program, and returns whether there is one. Without a way to put it aside, this is all that `start` waits for.
  const shut = (failed, error) => {
    if (!own) return 1;
    own.listening.abort();
    cancelAnimationFrame(frame);
    cancelAnimationFrame(gliding);
    clearTimeout(timer);
    clearTimeout(speaking);
    frame = 0;
    own = null;
    layer.remove();
    parts.clear();
    layer.replaceChildren(area);
    if (error) page.fail?.(error); else page.go?.(failed);
    page.fail = page.go = null;
    return canPark ? 1 : 0;
  };

  page.shut = error => shut(1, error);
  page.isOpen = () => own !== null;

  // ---- when to draw ----

  let frame = 0;
  let timer = 0;
  const draw = () => { frame ||= requestAnimationFrame(() => { frame = 0; tell("tick"); }); };
  /// The next picture, or the next change that comes by itself, such as the cursor of an input that blinks. Below 0 is none.
  const next = milliseconds => {
    clearTimeout(timer);
    if (milliseconds === 0) draw(); else if (milliseconds > 0) timer = setTimeout(draw, milliseconds);
  };

  // ---- the size ----

  /// In points of the screen, as a browser rounds them itself, if it says so.
  let points = null;
  const measure = () => {
    const scale = devicePixelRatio || 1;
    const [width, height] = [canvas.clientWidth, canvas.clientHeight].map((size, i) => {
      const rounded = Math.round(size * scale);
      // It can be one less or more. On screens that a browser only pretends to have, this says something else.
      return points && Math.abs(points[i] - rounded) <= 1 ? points[i] : rounded;
    });
    tell("size", width / scale, height / scale, scale);
  };
  const watchSize = signal => {
    const observer = new ResizeObserver(entries => {
      const box = entries[0].devicePixelContentBoxSize?.[0];
      points = box ? [box.inlineSize, box.blockSize] : null;
      measure();
    });
    const observe = () => {
      try { observer.observe(canvas, { box: "device-pixel-content-box" }); } catch { observer.observe(canvas); }
      // Zooming and another screen change this, and a query is only about one number.
      matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener("change", () => { points = null; measure(); observer.disconnect(); observe(); }, { once: true, signal });
    };
    observe();
    signal.addEventListener("abort", () => observer.disconnect());
  };

  // ---- what people chose for their system ----

  const wishes = ["(prefers-color-scheme: dark)", "(prefers-contrast: more)", "(prefers-reduced-motion: reduce)", "(forced-colors: active)"].map(wish => matchMedia(wish));
  const look = () => {
    const [dark, contrast, still, forced] = wishes.map(wish => wish.matches);
    return (dark ? 1 : 0) | (contrast || forced ? 2 : 0) | (still ? 4 : 0) | (apple ? 8 : 0);
  };

  // ---- listening ----

  const heldBy = event => (event.shiftKey ? 1 : 0) | (event.ctrlKey ? 2 : 0) | (event.altKey ? 4 : 0) | (event.metaKey ? 8 : 0) | (event.repeat ? 16 : 0);
  /// In a page, 1 is the middle button and 2 the right one.
  const buttonOf = event => [0, 2, 1][event.button] ?? event.button;
  const point = (what, event, dx = 0, dy = 0, clicks = 1) =>
    tell("pointer", what, event.offsetX, event.offsetY, dx, dy, buttonOf(event), clicks, heldBy(event), event.timeStamp);

  let active = false;
  const isOurs = element => element === canvas || layer.contains(element);
  const isActive = () => document.hasFocus() && isOurs(document.activeElement);
  const setActive = now => {
    if (now === active) return;
    active = now;
    tell("told", now ? ACTIVATE : DEACTIVATE, 0);
  };

  const listen = signal => {
    const on = (target, names, does, more) => { for (const name of names.split(" ")) target.addEventListener(name, does, { signal, ...more }); };
    watchSize(signal);
    for (const wish of wishes) on(wish, "change", () => tell("told", APPEARANCE, look()));

    // A mouse that is pressed belongs to the window until it is released, wherever it goes.
    on(canvas, "pointerdown", event => { if (event.pointerType === "mouse") canvas.setPointerCapture(event.pointerId); else touch(event); });
    on(canvas, "mousemove", event => point(MOVE, event));
    on(canvas, "mousedown", event => {
      // Otherwise the page would take the keyboard away, and choose texts.
      event.preventDefault();
      if (!isOurs(document.activeElement)) canvas.focus({ preventScroll: true });
      point(DOWN, event, 0, 0, event.detail);
    });
    on(canvas, "mouseup", event => point(UP, event));
    on(canvas, "mouseleave", event => point(LEAVE, event));
    on(canvas, "contextmenu dragstart", event => event.preventDefault());
    on(canvas, "wheel", event => {
      // Two fingers that go apart arrive as a wheel with the control key, also if nobody holds that.
      if (event.ctrlKey) { event.preventDefault(); point(ZOOM, event, 0, Math.exp(-event.deltaY / 100) - 1); return; }
      const by = [1, 16, canvas.clientHeight][event.deltaMode];
      const sideways = event.shiftKey && event.deltaX === 0;
      if (point(WHEEL, event, (sideways ? event.deltaY : event.deltaX) * by, sideways ? 0 : event.deltaY * by)) event.preventDefault();
    }, { passive: false });
    // Safari has events of its own for that.
    let before = 1;
    on(canvas, "gesturestart gesturechange", event => {
      event.preventDefault();
      if (event.type === "gesturechange") tell("pointer", ZOOM, event.offsetX ?? 0, event.offsetY ?? 0, 0, event.scale / before - 1, 0, 1, 0, event.timeStamp);
      before = event.scale;
    });

    for (const target of [canvas, layer]) {
      on(target, "keydown", pressKey);
      on(target, "keyup", releaseKey);
      on(target, "focusin", () => setActive(true));
      on(target, "focusout", event => { if (!isOurs(event.relatedTarget)) setActive(false); });
      on(target, "copy cut paste", exchange);
      // Only then does Safari offer to copy, where the page itself has nothing that is chosen.
      on(target, "beforecopy beforecut beforepaste", event => event.preventDefault());
    }
    on(window, "blur", () => setActive(false));
    on(window, "focus", () => setActive(isActive()));

    on(area, "input", takeInput);
    on(area, "compositionstart", () => { composing = true; });
    on(area, "compositionend", () => { composing = false; takeInput(); });
    on(document, "selectionchange", () => {
      if (document.activeElement !== area || composing || area.selectionStart === chosen[0] && area.selectionEnd === chosen[1]) return;
      tell("choose", base + lengthOf(area.value.slice(0, area.selectionStart)), base + lengthOf(area.value.slice(0, area.selectionEnd)));
    });

    on(layer, "click", event => { if (ids.has(event.target)) tell("part", PRESS, ids.get(event.target)); });
    on(layer, "focusin", event => { if (ids.has(event.target) && !focusing) tell("part", FOCUS, ids.get(event.target)); });
    on(document.fonts, "loadingdone", () => { forgetFonts(); tell("lost"); });
  };

  /// A finger moves what is below it as a wheel would, and only clicks if it stays where it is. What people drag, such as a
  /// slider, gets it as a mouse.
  let gliding = 0;
  const touch = event => {
    event.preventDefault();
    cancelAnimationFrame(gliding);
    const [startX, startY] = [event.offsetX, event.offsetY];
    const drags = tell("pointer", MOVE, startX, startY, 0, 0, 0, 1, 32, event.timeStamp);
    const own = new AbortController();
    const on = (names, does) => { for (const name of names.split(" ")) canvas.addEventListener(name, more => { if (more.pointerId === event.pointerId) does(more); }, { signal: own.signal }); };
    canvas.setPointerCapture(event.pointerId);
    let last = event;
    let moves = false;
    /// In points for each millisecond.
    let speed = [0, 0];
    const scroll = (x, y, time) => tell("pointer", WHEEL, startX, startY, x, y, 0, 1, 0, time);
    /// Goes on after the finger let go, slower and slower, as phones do it.
    const glide = before => now => {
      const left = 0.998 ** (now - before);
      scroll(...speed.map(each => each * (1 - left) / 0.002), now);
      speed = speed.map(each => each * left);
      if (Math.hypot(...speed) > 0.02) gliding = requestAnimationFrame(glide(now)); else point(LEAVE, event);
    };
    if (drags) point(DOWN, event);
    on("pointermove", more => {
      if (drags) { point(MOVE, more); return; }
      moves ||= Math.hypot(more.offsetX - startX, more.offsetY - startY) > 8;
      if (!moves) return;
      const way = [last.offsetX - more.offsetX, last.offsetY - more.offsetY];
      const time = Math.max(more.timeStamp - last.timeStamp, 1);
      speed = speed.map((each, i) => each * 0.2 + way[i] / time * 0.8);
      scroll(...way, more.timeStamp);
      last = more;
    });
    on("pointerup pointercancel", more => {
      own.abort();
      // A finger that rested before it let go wants to stay there.
      if (moves && more.timeStamp - last.timeStamp < 60) { gliding = requestAnimationFrame(glide(performance.now())); return; }
      if (!drags && !moves && more.type === "pointerup") {
        if (!isOurs(document.activeElement)) canvas.focus({ preventScroll: true });
        point(DOWN, event);
      }
      if (drags || !moves) point(UP, more);
      point(LEAVE, more);
    });
  };

  // ---- keys ----

  /// What is on the keys of this keyboard. Only Chrome tells.
  let layout = null;
  navigator.keyboard?.getLayoutMap?.().then(map => { layout = map; }, () => {});

  /// What a key says without any other, with Shift if that is held, and the digit on it.
  const lettersOf = event => {
    if (/^F\d+$/.test(event.key)) return [event.key.toLowerCase(), "", ""];
    const digit = /^Digit(\d)$/.exec(event.code)?.[1] ?? "";
    const american = /^Key(.)$/.exec(event.code)?.[1].toLowerCase() ?? (digit || (SIGNS[event.code] ?? ""));
    // With the Option key, a Mac has other letters on them.
    const typed = [...event.key].length === 1 && !(apple && event.altKey) ? event.key : "";
    const plain = layout?.get(event.code) ?? (event.shiftKey && !/\p{L}/u.test(typed) && !/\d/.test(typed) ? american || typed : typed.toLowerCase());
    // Shortcuts have Latin letters, also on a Greek or Russian keyboard.
    return [plain && plain.codePointAt(0) < 0x250 ? plain : american || plain, typed, digit];
  };

  /// Whether it brings up a text, and is no shortcut.
  const isText = event => [...event.key].length === 1 || event.key === "Dead"
    ? !event.metaKey && (apple ? !event.ctrlKey : !event.ctrlKey && !event.altKey || event.ctrlKey && event.altKey || event.getModifierState("AltGraph")) : false;

  const sendKey = (what, event, letters, text) => {
    const [at, size] = give(letters.join("\0"));
    return tell("key", what, Math.max(KEYS.indexOf(event.key), 0), at, size, heldBy(event), text ? 1 : 0, event.timeStamp);
  };
  const isMain = event => apple ? event.metaKey : event.ctrlKey;
  /// Whether it is a key that only changes what others do. Only the main key alone says which keys there are: a picture of the screen takes ⇧⌘4.
  const changesOthers = event => {
    if (event.key === "Meta" || event.key === "Control" || event.key === "Shift" || event.key === "Alt") tell("told", HELD, (heldBy(event) & 15) === (apple ? 8 : 2) ? 1 : 0);
    else return event.key === "CapsLock" || event.key === "AltGraph";
    return true;
  };

  const pressKey = event => {
    // An input method has it.
    if (event.isComposing || event.keyCode === 229) return;
    if (changesOthers(event)) return;
    const letters = lettersOf(event);
    // The browser makes `copy`, `cut` and `paste` of these, and only then lets a page use the clipboard.
    if (isMain(event) && !event.altKey && !event.shiftKey && ["c", "x", "v"].includes(letters[0])) return;
    if (sendKey(KEY, event, letters, isText(event))) event.preventDefault();
  };
  const releaseKey = event => {
    if (event.isComposing || event.keyCode === 229 || changesOthers(event)) return;
    sendKey(KEY_UP, event, lettersOf(event), false);
  };

  // ---- the clipboard ----

  /// The event during which a page may use it without asking.
  let clip = null;
  const exchange = event => {
    event.preventDefault();
    clip = event;
    const letter = { copy: "c", cut: "x", paste: "v" }[event.type];
    sendKey(KEY, { key: letter, shiftKey: false, ctrlKey: !apple, altKey: false, metaKey: apple, repeat: false, timeStamp: event.timeStamp }, [letter, letter, ""], false);
    clip = null;
  };
  const copy = text => {
    if (clip) clip.clipboardData.setData("text/plain", text);
    else navigator.clipboard?.writeText(text).catch(() => {});
  };
  const paste = () => {
    const send = text => { if (text) tell("text", TEXT, ...give(text), -1, -1, 0, 1); };
    if (clip) send(clip.clipboardData.getData("text/plain")); else navigator.clipboard?.readText().then(send, () => {});
  };

  // ---- texts and input methods ----

  // A page only gets texts through an element that has some. So there is one nobody sees, which always has what is around the cursor
  // of the input. What changes in it is told to the program. That way accents that replace a letter, dictation, corrections
  // and the keyboards of phones work as in any other input.
  const layer = document.createElement("div");
  const area = document.createElement("textarea");
  layer.style.cssText = "position:absolute;width:0;height:0;overflow:visible;opacity:0;pointer-events:none;user-select:none;-webkit-user-select:none";
  area.style.cssText = "position:absolute;width:1px;height:16px;padding:0;border:0;outline:0;resize:none;overflow:hidden;font-size:16px;white-space:pre";
  for (const [name, value] of Object.entries({ autocapitalize: "off", autocomplete: "off", autocorrect: "off", spellcheck: "false", tabindex: "-1" })) area.setAttribute(name, value);
  layer.append(area);
  let composing = false;
  let writes = false;
  /// What the program knows, what is chosen in it, and which byte of the whole text it begins with.
  let known = "";
  let chosen = [0, 0];
  let base = 0;

  const takeInput = () => {
    const now = area.value;
    // An input method can still change what is not written yet, wherever its own cursor is in that.
    const end = composing ? now.length - (known.length - chosen[1]) : area.selectionEnd;
    const to = known.length - (now.length - end);
    let from = 0;
    while (from < chosen[0] && from < to && from < end && known[from] === now[from]) from++;
    // Not in the middle of a letter that has two units.
    if (from > 0 && /[\ud800-\udbff]/.test(now[from - 1])) from--;
    const text = now.slice(from, end);
    if (!composing && text === "" && from >= to) return;
    const same = from === chosen[0] && to === chosen[1];
    const at = lengthOf(now.slice(from, area.selectionEnd));
    tell("text", composing ? COMPOSE : TEXT, ...give(text), same ? -1 : base + lengthOf(known.slice(0, from)), same ? -1 : base + lengthOf(known.slice(0, to)), at, 0);
  };

  /// Who gets texts, and where: `kind` is 0 for nobody, 1 for one line, 2 for several, and 3 for what nobody may see.
  const write = (kind, x, y, height, at, size, from, to, first) => {
    place();
    if (kind === 0) {
      if (writes) { writes = false; composing = false; if (active) focusPart(); }
      return;
    }
    if (!composing) {
      const [text, start, end] = [page.text(at, size), page.text(at, from).length, page.text(at, to).length];
      base = first;
      known = text;
      if (area.value !== text) area.value = text;
      if (area.selectionStart !== start || area.selectionEnd !== end) area.setSelectionRange(start, end);
      chosen = [start, end];
    }
    area.style.left = `${x}px`;
    area.style.top = `${y}px`;
    area.style.height = area.style.fontSize = `${Math.max(height, 16)}px`;
    area.setAttribute("aria-multiline", String(kind === 2));
    area.style.webkitTextSecurity = kind === 3 ? "disc" : "none";
    if (!writes || active && document.activeElement !== area) { writes = true; if (active) area.focus({ preventScroll: true }); }
  };

  /// The menu of the browser for texts, which has more in it than ours could: it opens for whatever is below the pointer.
  const menu = (x, y) => {
    Object.assign(area.style, { left: `${x - 8}px`, top: `${y - 8}px`, width: "16px", pointerEvents: "auto" });
    const back = () => Object.assign(area.style, { width: "1px", pointerEvents: "none" });
    addEventListener("contextmenu", () => setTimeout(back), { once: true, capture: true });
    setTimeout(back, 1000);
  };

  // ---- screen readers ----

  // For each part of the window that says or does something, there is an element at the same place that nobody sees.
  const parts = new Map();
  const ids = new WeakMap();
  let speaking = 0;
  let count = 0;
  let focus = 0n;
  let focusing = false;
  const place = () => { layer.style.left = `${canvas.offsetLeft}px`; layer.style.top = `${canvas.offsetTop}px`; };
  /// Soon, and once for all that happens until then.
  const speak = () => { speaking ||= setTimeout(() => { speaking = 0; count = 0; tell("parts"); }, 100); };

  const describe = (id, role, state, name, nameSize, value, valueSize, x, y, width, height, at, from, to) => {
    let element = parts.get(id);
    if (!element) {
      element = document.createElement("div");
      ids.set(element, id);
      element.tabIndex = -1;
      parts.set(id, element);
    }
    if (layer.children[count + 1] !== element) layer.insertBefore(element, layer.children[count + 1] ?? null);
    count += 1;
    const [says, holds] = [page.text(name, nameSize), page.text(value, valueSize)];
    const seen = [role, state, says, holds, x, y, width, height, at, from, to].join("\0");
    if (element.seen === seen) return;
    element.seen = seen;
    element.style.cssText = `position:absolute;overflow:hidden;white-space:pre;left:${x}px;top:${y}px;width:${width}px;height:${height}px`;
    const [disabled, checked, several, upright] = [state & 1, state & 2, state & 4, state & 8];
    const has = { role: ROLES[role] };
    if (role === 1) element.textContent = says; else has["aria-label"] = says;
    if (role === 2) has["aria-level"] = 2;
    if (role === 3 || role === 9) has["aria-pressed"] = checked ? "true" : null;
    if (role === 4 || role === 5) has["aria-checked"] = checked ? "true" : "false";
    if (role === 6 || role === 13) Object.assign(has, { "aria-valuenow": at, "aria-valuemin": from, "aria-valuemax": to, "aria-orientation": role === 13 && upright ? "vertical" : "horizontal" });
    if (role === 7 || role === 12) { has["aria-multiline"] = several ? "true" : "false"; element.textContent = holds; }
    if (disabled) has["aria-disabled"] = "true";
    for (const name of ["role", "aria-label", "aria-level", "aria-pressed", "aria-checked", "aria-valuenow", "aria-valuemin", "aria-valuemax", "aria-orientation", "aria-multiline", "aria-disabled"]) {
      if (has[name] === undefined || has[name] === null || has[name] === "") element.removeAttribute(name); else element.setAttribute(name, has[name]);
    }
  };
  /// After all of them: the others are gone. `label` is the name of the input that has the keyboard.
  const described = (id, label, size) => {
    for (const element of [...layer.children].slice(count + 1)) { parts.delete(ids.get(element)); element.remove(); }
    focus = id;
    area.setAttribute("aria-label", page.text(label, size));
    place();
    if (active && !writes) focusPart();
  };
  /// The keyboard is where the program says, so that screen readers say it too.
  const focusPart = () => {
    const element = parts.get(focus) ?? canvas;
    if (document.activeElement === element) return;
    focusing = true;
    element.focus({ preventScroll: true });
    focusing = false;
  };

  if (canvas) {
    canvas.tabIndex = Math.max(canvas.tabIndex, 0);
    Object.assign(canvas.style, { touchAction: "none", outline: "none", userSelect: "none", webkitUserSelect: "none", webkitTouchCallout: "none" });
    canvas.setAttribute("role", "application");
  }

  let woken = false;
  return {
    ui_open(...functions) { open(...functions); },
    ui_mayOpen: () => !canvas ? 0 : own || page.inside > 0 ? 1 : 2,
    ui_close: failed => shut(failed, null),
    ui_wait: page.park(page.wait),
    ui_next: next,
    ui_title(at, size) { const title = page.text(at, size); page.title?.(title); canvas.setAttribute("aria-label", title); },
    ui_least(width, height) { canvas.style.minWidth = `${width}px`; canvas.style.minHeight = `${height}px`; },
    ui_point(pointer) { canvas.style.cursor = POINTERS[pointer]; },
    ui_copy(at, size) { copy(page.text(at, size)); },
    ui_paste: paste,
    ui_menu: menu,
    ui_write: write,
    ui_speak: speak,
    ui_part: describe,
    ui_parts: described,
    /// From inside of whatever runs, so it is only noted.
    ui_wake() { if (woken) return; woken = true; setTimeout(() => { woken = false; tell("told", WAKE, 0); }); },
    ...connectFonts(page),
    ...connectGraphics(page, () => tell("lost")),
  };
}

// ---- letters ----

/// The fonts, by the number that the program knows them by. A letter is a number too: its place in `letters`.
const fonts = [];
const forgetFonts = () => { for (const font of fonts) { font.words.clear(); font.older.clear(); font.wide.clear(); font.metrics = null; } };
/// Scripts whose letters change with those around them, so that a word is only right as a whole.
const JOINED = /[\u0590-\u08ff\u0900-\u109f\u1780-\u17ff\u1800-\u18af\ufb1d-\ufdff\ufe70-\ufeff]/;
const FROM_RIGHT = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]/;
/// Scripts without spaces, whose lines can end nearly everywhere, but not before or after some signs.
const WIDE = /[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef]|\p{Extended_Pictographic}/u;
const NOT_FIRST = /^[、。，．・：；？！゛゜ヽヾゝゞ々ー）］｝」』】〕〉》〙〗〟’”ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ)\]}!?,.:;%]/;
const NOT_LAST = /[（［｛「『【〔〈《〘〖〝‘“(\[{$£¥]$/;
/// Letters between which a long word can be measured in parts: what they look like does not depend on others far away.
const PLAIN = /^[\x20-\x7e]$/;
const COLORED = /\p{Emoji_Presentation}|\ufe0f/u;
const splitter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;
const lettersIn = text => /^[\x20-\x7e\u00a0-\u02ff\u0370-\u0482\u048a-\u0530]*$/.test(text) || !splitter ? [...text] : Array.from(splitter.segment(text), part => part.segment);

function connectFonts(page) {
  const paper = new OffscreenCanvas(64, 64);
  const pen = paper.getContext("2d", { willReadFrequently: true });

  const widthOf = (font, text) => {
    let width = font.wide.get(text);
    if (width === undefined) { pen.font = font.css; width = pen.measureText(text).width; font.wide.set(text, width); }
    return width;
  };
  const numberOf = (font, letter) => {
    let number = font.numbers.get(letter);
    // The program has 16 bits for it. Nobody sees that many different ones, but then the first ones are used again.
    if (number === undefined) { number = font.letters.length % 65536; font.letters[number] = letter; font.numbers.set(letter, number); }
    return number;
  };
  /// The letters of a word with the space behind it: four numbers for each, which are its number, its first byte, what it is, and its width.
  const wordOf = (font, word) => {
    const letters = lettersIn(word);
    const back = FROM_RIGHT.test(word);
    const whole = JOINED.test(word) ? word.trimEnd() : "";
    pen.font = font.css;
    const found = [];
    let [byte, text, before] = [0, "", 0];
    // Where `text` begins, and how many letters it has.
    let [from, count] = [0, 0];
    const plain = letter => PLAIN.test(letter) || WIDE.test(letter);
    letters.forEach((letter, i) => {
      // Measuring all of a long word for each of its letters would take the square of its length. So it goes on with the last four, which
      // is enough for a ligature and for letters that move closer together. Browsers also add up widths with 32 bits: 4,000 letters are off
      // by more than a point, and parts are not.
      if (count >= 32 && !whole && plain(letter) && letters.slice(i - 4, i).every(plain)) {
        text = letters.slice(i - 4, i).join("");
        from = before - (pen.measureText(text).width - widthOf(font, letters[i - 1]));
        count = 4;
      }
      text += letter;
      count += 1;
      // How far it is from the first one, with what the font says about each two of them.
      const at = i === 0 ? 0 : whole ? before : Math.max(from + pen.measureText(text).width - widthOf(font, letter), before);
      if (i > 0) found[i - 1].width = at - found[i - 1].at;
      const ends = i > 0 && (/[-\u2010\u2013\u2014\u200b/]$/.test(letters[i - 1]) && !/^\d/.test(letter) || WIDE.test(letter) || WIDE.test(letters[i - 1])) && !NOT_FIRST.test(letter) && !NOT_LAST.test(letters[i - 1]);
      // A word whose letters are joined is drawn with the first of them. The others only say where the cursor can be.
      const number = whole ? (i === 0 ? numberOf(font, whole) : 65535) : /^\s/.test(letter) ? 65535 : numberOf(font, letter);
      found.push({ number, byte, kind: (back ? 1 : 0) | (/^\s/.test(letter) ? 2 : 0) | (ends ? 4 : 0), at, width: 0 });
      byte += encoder.encode(letter).length;
      before = whole ? pen.measureText(text).width : at;
    });
    if (found.length > 0) found.at(-1).width = from + pen.measureText(text).width - found.at(-1).at;
    return { found, bytes: byte };
  };
  /// Words come again and again, so each is only measured once. After 10,000, a new map begins, and what is still used moves over from the
  /// old one. So a text with more words than that does not lose any of them.
  const knownWord = (font, word) => {
    let known = font.words.get(word);
    if (known) return known;
    known = font.older.get(word) ?? (word === "\n" ? { found: [{ number: 65535, kind: 8, byte: 0, width: 0 }], bytes: 1 } : wordOf(font, word));
    font.words.set(word, known);
    return known;
  };

  return {
    /// `families` have line breaks between them. The names that CSS has for the fonts of a system are the same here.
    ui_font(families, size, height, weight, italic, mono, into) {
      const own = ["system-ui", "ui-serif", "ui-rounded", "ui-monospace", "monospace", "sans-serif", "serif"];
      const names = page.text(families, size).split("\n").filter(name => name !== "").map(name => own.includes(name) ? name === "monospace" ? "ui-monospace, Menlo, Consolas, monospace" : name : `"${name.replace(/["\\]/g, "")}"`);
      names.push(mono ? 'ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace' : "system-ui, sans-serif");
      const css = `${italic ? "italic " : ""}${weight} ${height}px ${names.join(", ")}`;
      let number = fonts.findIndex(font => font.css === css);
      if (number < 0) { number = fonts.length; fonts.push({ css, words: new Map(), older: new Map(), wide: new Map(), letters: [], numbers: new Map(), metrics: null }); }
      // Rounded to whole points, so of a font that is large.
      if (!fonts[number].metrics) {
        pen.font = css.replace(`${height}px`, "1000px");
        const { fontBoundingBoxAscent: up, fontBoundingBoxDescent: down } = pen.measureText("x");
        fonts[number].metrics = [up * height / 1000, down * height / 1000];
      }
      new Float64Array(page.memory.buffer, into >>> 0, 2).set(fonts[number].metrics);
      return number;
    },

    /// The letters of a text, for "ui/fonts", which makes lines of them. The program lets go of the memory. How many there are is at `into`.
    ui_shape(number, at, size, into) {
      const font = fonts[number];
      const text = page.text(at, size);
      if (font.words.size > 10000) { font.older = font.words; font.words = new Map(); }
      const words = text.match(/\n|[^\s\n]*[^\S\n]*/g).filter(word => word !== "").map(word => knownWord(font, word));
      const total = words.reduce((sum, word) => sum + word.found.length, 0);
      const room = page.room(total * 16);
      const [whole, parts] = [new Int32Array(page.memory.buffer, room, total * 4), new Float32Array(page.memory.buffer, room, total * 4)];
      let [i, byte] = [0, 0];
      for (const { found, bytes } of words) {
        for (const letter of found) {
          whole[i] = letter.number;
          whole[i + 1] = byte + letter.byte;
          whole[i + 2] = letter.kind;
          parts[i + 3] = letter.width;
          i += 4;
        }
        byte += bytes;
      }
      new Int32Array(page.memory.buffer, into >>> 0, 1)[0] = total;
      return room;
    },

    /// Draws a letter and returns its points: one byte each, or four if it has colors. Its width, height, distance to the left and
    /// top, and whether it has colors are at `into`.
    ui_letter(number, id, quarter, scale, into) {
      const [font, letter] = [fonts[number], fonts[number].letters[id]];
      const about = new Int32Array(page.memory.buffer, into >>> 0, 5);
      about.fill(0);
      if (letter === undefined) return 0;
      pen.font = font.css;
      const box = pen.measureText(letter);
      const shift = quarter / 4;
      // Two more points on each side, for soft edges and since browsers round these numbers.
      const left = Math.floor(-box.actualBoundingBoxLeft * scale + shift) - 2;
      const top = Math.floor(-box.actualBoundingBoxAscent * scale) - 2;
      const width = Math.ceil(box.actualBoundingBoxRight * scale + shift) + 2 - left;
      const height = Math.ceil(box.actualBoundingBoxDescent * scale) + 2 - top;
      if (!(width > 4 && height > 4)) return 0;
      if (paper.width < width || paper.height < height) { paper.width = Math.max(paper.width, width); paper.height = Math.max(paper.height, height); }
      // A larger canvas forgets this. Letters are black, since browsers make light ones thicker, and only how much is covered counts.
      Object.assign(pen, { font: font.css, fillStyle: "#000", textBaseline: "alphabetic", textAlign: "left", direction: FROM_RIGHT.test(letter) ? "rtl" : "ltr" });
      if (pen.direction === "rtl") pen.textAlign = "left";
      // Safari only keeps a quarter of a point if the letters are turned, by however little.
      pen.setTransform(scale, 0.00001, 0, scale, shift - left, -top);
      pen.fillText(letter, 0, 0);
      const { data } = pen.getImageData(0, 0, width, height);
      pen.setTransform(1, 0, 0, 1, 0, 0);
      pen.clearRect(0, 0, width, height);
      const colored = COLORED.test(letter);
      const room = page.room(width * height * (colored ? 4 : 1));
      const points = page.bytes(room, width * height * (colored ? 4 : 1));
      // A canvas gives colors that are not multiplied by their opacity.
      if (colored) for (let i = 0; i < data.length; i += 4) { const share = data[i + 3] / 255; for (let j = 0; j < 3; j++) points[i + j] = data[i + j] * share + 0.5; points[i + 3] = data[i + 3]; }
      else for (let i = 0; i < points.length; i++) points[i] = data[i * 4 + 3];
      new Int32Array(page.memory.buffer, into >>> 0, 5).set([width, height, left, top, colored ? 1 : 0]);
      return room;
    },
  };
}

// ---- drawing ----

/// So many numbers of 4 bytes are in a row of the texture with the quads, four in each point. A quad has 20 of them.
const ACROSS = 1020 * 4;

/// The same as in "ui/gpu.macos.amy", which says what each part does: change both. A test compares the pictures. The quads and the numbers behind them are in a
/// texture, as whole numbers, because WebGL has no memory that a shader can read from any place, and could change some fractions.
const SHARED = `#version 300 es
precision highp float; precision highp int; precision highp usampler2D; precision highp sampler2D;
uniform usampler2D words;
uniform vec2 size;
uniform int numbers;
uvec4 texel(int at) { return texelFetch(words, ivec2(at % 1020, at / 1020), 0); }
float N(int at) { at += numbers; return uintBitsToFloat(texel(at >> 2)[at & 3]); }
vec4 four(int n) { return vec4(N(n), N(n + 1), N(n + 2), N(n + 3)); }
struct Quad { vec2 at, size; vec4 clip, uv; uint color, border; float radius, thick; int kind, a, b, c; };
Quad quadAt(int number) {
  int at = number * 5;
  vec4 box = uintBitsToFloat(texel(at)), clip = uintBitsToFloat(texel(at + 1)), uv = uintBitsToFloat(texel(at + 2));
  uvec4 look = texel(at + 3); ivec4 more = ivec4(texel(at + 4));
  return Quad(box.xy, box.zw, clip, uv, look.x, look.y, uintBitsToFloat(look.z), uintBitsToFloat(look.w), more.x, more.y, more.z, more.w);
}
`;
const PLACE = `${SHARED}
uniform int first;
out vec2 place; out vec2 uv; flat out int number;
void main() {
  number = first + gl_InstanceID;
  Quad q = quadAt(number);
  float around = (q.kind == 3 ? q.thick * 1.5 : 0.0) + (q.c != 0 ? 1.0 : 0.0);
  vec2 from = max(q.at - around, q.clip.xy), to = max(from, min(q.at + q.size + around, q.clip.zw));
  place = vec2((gl_VertexID & 1) != 0 ? to.x : from.x, (gl_VertexID & 2) != 0 ? to.y : from.y);
  vec2 seen = place;
  if (q.c != 0) seen = vec2(N(q.c) * place.x + N(q.c + 2) * place.y + N(q.c + 4), N(q.c + 1) * place.x + N(q.c + 3) * place.y + N(q.c + 5));
  gl_Position = vec4(seen / size * vec2(2, -2) + vec2(-1, 1), 0, 1);
  uv = q.uv.xy + (place - q.at) / q.size * q.uv.zw;
}`;
const SHADE = `${SHARED}
uniform sampler2D letters; uniform sampler2D emoji; uniform sampler2D picture;
in vec2 place; in vec2 uv; flat in int number;
out vec4 result;
#define saturate(x) clamp(x, 0.0, 1.0)
vec4 color(uint c) { return vec4(c & 255u, c >> 8 & 255u, c >> 16 & 255u, c >> 24) / 255.0; }
vec4 over(vec4 c, float share) { return vec4(c.rgb * c.a, c.a) * share; }
float outsideOf(vec2 p, vec2 middle, float radius) {
  vec2 d = abs(p) - middle + radius;
  return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - radius;
}
vec2 erf2(vec2 x) { vec2 s = sign(x), a = abs(x); x = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a; x *= x; return s - s / (x * x); }

struct Shell { vec2 from, size; vec4 across, down; };
Shell shell(int n) { return Shell(vec2(N(n), N(n + 1)), vec2(N(n + 2), N(n + 3)), four(n + 4), four(n + 8)); }
float outsideOf(vec2 place, Shell s) {
  vec2 middle = s.size / 2.0, p = place - s.from - middle;
  int i = p.y < 0.0 ? (p.x < 0.0 ? 0 : 1) : (p.x < 0.0 ? 3 : 2);
  vec2 r = vec2(s.across[i], s.down[i]), d = abs(p) - middle;
  if (r.x <= 0.0 || r.y <= 0.0) return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
  vec2 e = d + r;
  if (e.x <= 0.0 || e.y <= 0.0) return max(d.x, d.y);
  if (r.x == r.y) return length(e) - r.x;
  float k = length(e / r);
  return (k - 1.0) * k / max(length(e / (r * r)), 0.000001);
}
float masked(vec2 place, int mask) {
  float share = 1.0;
  while (mask > 0) { share *= saturate(0.5 - outsideOf(place, shell(mask))); mask = int(N(mask + 12)); }
  return share;
}

float softBox(vec2 place, Shell s, float soft) {
  vec2 middle = s.size / 2.0, p = place - s.from - middle;
  float r = min((s.across[0] + s.across[1] + s.across[2] + s.across[3]) / 4.0, min(middle.x, middle.y));
  float low = p.y - middle.y, high = p.y + middle.y, from = clamp(-3.0 * soft, low, high), to = clamp(3.0 * soft, low, high);
  float by = (to - from) / 8.0, y = from + by * 0.5, sum = 0.0;
  for (int i = 0; i < 8; i++, y += by) {
    float d = min(middle.y - r - abs(p.y - y), 0.0), wide = middle.x - r + sqrt(max(0.0, r * r - d * d));
    vec2 all2 = 0.5 + 0.5 * erf2((p.x + vec2(-wide, wide)) * (0.70711 / soft));
    sum += (all2.y - all2.x) * exp(-(y * y) / (2.0 * soft * soft)) / (2.50663 * soft) * by;
  }
  return sum;
}

vec4 frame(vec2 place, vec4 fill, int n, float unit) {
  Shell s = shell(n);
  vec4 wide = four(n + 12);
  float edge = outsideOf(place, s), cover = saturate(0.5 - edge / unit);
  if (wide == vec4(0.0)) return fill * cover;
  Shell inside = Shell(s.from + wide.xy, max(s.size - wide.xy - wide.zw, 0.0), max(s.across - wide.xzzx, 0.0), max(s.down - wide.yyww, 0.0));
  vec2 p = place - s.from;
  vec4 deep = mix(vec4(1e9), vec4(p, s.size - p) / max(wide, 0.0001), greaterThan(wide, vec4(0.0)));
  int side = 0;
  for (int i = 1; i < 4; i++) if (deep[i] < deep[side]) side = i;
  vec4 line = four(n + 20 + side * 4);
  float w = wide[side], depth = deep[side], along = side % 2 == 0 ? p.y : p.x, total = side % 2 == 0 ? s.size.y : s.size.x;
  int style = int(N(n + 16 + side));
  bool first = side < 2;
  if (style == 1) { float period = (total - 2.0 * w) / max(1.0, floor((total + w) / (w * 3.0) + 0.5) - 1.0); line *= saturate(0.5 + w - abs(fract((along - w) / period + 0.5) - 0.5) * period); }
  else if (style == 2) { float period = (total - w) / max(1.0, floor((total - w) / (w * 2.0) + 0.5)); line *= saturate(0.5 + w / 2.0 - length(vec2((fract((along - w / 2.0) / period + 0.5) - 0.5) * period, (depth - 0.5) * w))); }
  else if (style == 3) line *= saturate(0.5 + (abs(depth - 0.5) - 0.16667) * w);
  else if (style == 4 && first == (depth < 0.5) || style == 5 && first != (depth < 0.5) || style == 6 && first || style == 7 && !first) line.rgb *= 0.5;
  float inner = outsideOf(place, inside);
  return mix(fill, line + fill * (1.0 - line.a), saturate(min(0.5 + inner / unit, (inner - edge) / unit))) * cover;
}

vec4 gradient(vec2 place, int n, float unit) {
  float cover = saturate(0.5 - outsideOf(place, shell(n)) / unit);
  vec2 size = vec2(N(n + 14), N(n + 15)), p = place - vec2(N(n + 12), N(n + 13));
  if (N(n + 16) > 0.0) p.x -= size.x * floor(p.x / size.x); else if (p.x < 0.0 || p.x > size.x) return vec4(0.0);
  if (N(n + 17) > 0.0) p.y -= size.y * floor(p.y / size.y); else if (p.y < 0.0 || p.y > size.y) return vec4(0.0);
  p -= vec2(N(n + 20), N(n + 21));
  float kind = N(n + 18), at = kind == 0.0 ? dot(p, vec2(N(n + 22), N(n + 23))) : kind == 1.0 ? length(p * vec2(N(n + 22), N(n + 23))) : fract(atan(p.x, -p.y) / 6.2831853 - N(n + 22));
  int count = int(N(n + 26)), stops = n + 27;
  if (N(n + 19) > 0.0) { float first = N(stops), all1 = N(stops + (count - 1) * 5) - first; if (all1 > 0.0) at = first + fract((at - first) / all1) * all1; }
  vec4 seen = four(stops + 1);
  for (int i = 1; i < count && at > N(stops + (i - 1) * 5); i++) {
    float a = N(stops + (i - 1) * 5), b = N(stops + i * 5);
    seen = mix(four(stops + (i - 1) * 5 + 1), four(stops + i * 5 + 1), b > a ? saturate((at - a) / (b - a)) : 1.0);
  }
  return seen * cover;
}

vec4 curve(vec2 place, Quad q, int n, float unit) {
  int count = int(N(n)), ys = n + 7;
  float left0 = q.uv.x, wide = q.uv.y, along = (place.x - left0) / wide, end = left0 + wide * float(count - 1);
  int i = clamp(int(floor(along)), 0, count - 2);
  float t = saturate(along - float(i)), slope = (N(ys + i + 1) - N(ys + i)) / wide, high = mix(N(ys + i), N(ys + i + 1), t), low = q.uv.z, lean = 0.0;
  if (N(n + 1) > 0.0) { int bases = ys + count; low = mix(N(bases + i), N(bases + i + 1), t); lean = (N(bases + i + 1) - N(bases + i)) / wide; }
  float a = (place.y - high) / sqrt(1.0 + slope * slope) / unit, b = (place.y - low) / sqrt(1.0 + lean * lean) / unit;
  float left = mix(q.uv.w, 1.0, saturate(abs(place.y - low) / N(n + 2)));
  float ends = min(place.x - left0, end - place.x), inside = saturate(0.5 + ends / unit);
  vec4 seen = over(color(q.color), saturate(0.5 + a) * saturate(0.5 - b) * left * inside) + over(four(n + 3), saturate(0.5 - a) * saturate(0.5 + b) * left * inside);
  if (q.thick > 0.0) {
    int reach = min(int(ceil((q.thick / 2.0 + 1.0) / wide)), 8);
    float away = 1e9;
    for (int j = max(i - reach, 0); j <= min(i + reach, count - 2); j++) {
      vec2 from = vec2(left0 + wide * float(j), N(ys + j)), way = vec2(wide, N(ys + j + 1) - N(ys + j)), d = place - from;
      away = min(away, length(d - way * saturate(dot(d, way) / dot(way, way))));
    }
    vec4 line = over(color(q.border), saturate(0.5 - (away - q.thick / 2.0) / unit));
    seen = line + seen * (1.0 - line.a);
  }
  return q.radius > 0.0 ? seen * saturate(ends / q.radius) : seen;
}

vec4 pointOf(sampler2D from, vec2 uv) { return textureLod(from, uv / vec2(textureSize(from, 0)), 0.0); }
vec4 paint(Quad q, float unit) {
  if (q.kind == 1) return over(color(q.color), q.c != 0 ? pointOf(letters, uv).r : texelFetch(letters, ivec2(uv), 0).r);
  if (q.kind == 2) return (q.c != 0 ? pointOf(emoji, uv) : texelFetch(emoji, ivec2(uv), 0)) * color(q.color).a;
  vec2 middle = q.size / 2.0, p = place - q.at - middle;
  if (q.kind == 0) {
    float away = outsideOf(p, middle, q.radius);
    float cover = q.radius > 0.0 || q.c != 0 ? saturate(0.5 - away / unit) : 1.0;
    vec4 inner = over(color(q.color), 1.0);
    if (q.thick <= 0.0) return inner * cover;
    vec4 edge = over(color(q.border), 1.0);
    return mix(inner, edge + inner * (1.0 - edge.a), saturate(0.5 + away + q.thick)) * cover;
  }
  if (q.kind == 3) {
    float soft = q.thick * 0.5;
    vec2 low = erf2((p.x + vec2(middle.x, -middle.x)) / (soft * 1.4142)), high = erf2((p.y + vec2(middle.y, -middle.y)) / (soft * 1.4142));
    return over(color(q.color), (low.x - low.y) * (high.x - high.y) / 4.0);
  }
  if (q.kind == 4) {
    vec2 a = q.uv.xy, b = q.uv.zw - a, d = place - a;
    return over(color(q.color), saturate(0.5 - (length(d - b * saturate(dot(d, b) / max(dot(b, b), 0.0001))) - q.thick / 2.0)));
  }
  if (q.kind == 6) return frame(place, over(color(q.color), 1.0), q.a, unit);
  if (q.kind == 7) return gradient(place, q.a, unit) * color(q.color).a;
  if (q.kind == 8) {
    Shell caster = shell(q.a);
    float soft = N(q.a + 24), share = soft < 0.3 ? saturate(0.5 - outsideOf(place, caster) / unit) : softBox(place, caster, soft);
    float own = saturate(0.5 - outsideOf(place, shell(q.a + 12)) / unit);
    return over(color(q.color), N(q.a + 25) > 0.0 ? (1.0 - share) * own : share * (1.0 - own));
  }
  if (q.kind == 10) return curve(place, q, q.a, unit);
  // Pictures of a program have blue first.
  return textureLod(picture, uv, 0.0).bgra * color(q.color).a * (q.radius > 0.0 ? saturate(0.5 - outsideOf(p, middle, q.radius)) : 1.0);
}

void main() {
  Quad q = quadAt(number);
  float unit = max(length(dFdx(place)), 0.0001);
  vec4 seen = paint(q, q.c != 0 ? unit : 1.0);
  if (q.b != 0) seen *= masked(place, q.b);
  if (q.c != 0) {
    // WebGL counts from below.
    vec2 at = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y);
    if (at.x < N(q.c + 6) || at.y < N(q.c + 7) || at.x > N(q.c + 8) || at.y > N(q.c + 9)) seen = vec4(0.0);
    else seen *= masked(at, int(N(q.c + 10)));
  }
  result = seen;
}`;

function connectGraphics(page, lost) {
  /// By the number that the program knows them by: one for the window, and one for each `Screen` that takes photos.
  const all = [];

  const prepare = own => {
    const { gl } = own;
    const program = gl.createProgram();
    const shaders = [[gl.VERTEX_SHADER, PLACE], [gl.FRAGMENT_SHADER, SHADE]].map(([kind, source]) => {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
      return shader;
    });
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) {
      throw new Error(`the graphics processor cannot use the shaders: ${shaders.map(shader => gl.getShaderInfoLog(shader)).join("\n")}${gl.getProgramInfoLog(program)}`);
    }
    gl.useProgram(program);
    own.uniform = Object.fromEntries(["size", "numbers", "first", "words", "letters", "emoji", "picture"].map(name => [name, gl.getUniformLocation(program, name)]));
    ["words", "letters", "emoji", "picture"].forEach((name, i) => gl.uniform1i(own.uniform[name], i));
    gl.bindVertexArray(gl.createVertexArray());
    gl.enable(gl.BLEND);
    // Ours, and what was there as far as it can be seen through ours.
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    // Those of a context that was lost are gone with it.
    own.words = own.letters = own.emoji = null;
    own.pictures = new Map();
    own.rows = 0;
  };
  /// Makes a texture, in the place of the last one.
  const texture = (gl, unit, old, format, width, height, filter) => {
    gl.deleteTexture(old);
    const made = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, made);
    gl.texStorage2D(gl.TEXTURE_2D, 1, format, width, height);
    for (const [name, value] of [[gl.TEXTURE_MIN_FILTER, filter], [gl.TEXTURE_MAG_FILTER, filter], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, name, value);
    return made;
  };
  /// Puts numbers of 4 bytes into rows of the texture, from the start of one.
  const fill = (gl, row, at, count) => {
    const words = new Uint32Array(page.memory.buffer, at >>> 0, count);
    const whole = Math.floor(count / ACROSS);
    if (whole > 0) gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, row, ACROSS / 4, whole, gl.RGBA_INTEGER, gl.UNSIGNED_INT, words);
    const rest = count - whole * ACROSS;
    if (rest === 0) return;
    // The last point can have room for more than there is.
    const last = new Uint32Array(Math.ceil(rest / 4) * 4);
    last.set(words.subarray(whole * ACROSS));
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, row + whole, last.length / 4, 1, gl.RGBA_INTEGER, gl.UNSIGNED_INT, last);
  };

  const env = {
    /// Returns its number, or -1 if there is no WebGL 2.
    ui_openGpu(shown) {
      const canvas = shown ? page.canvas : new OffscreenCanvas(1, 1);
      const gl = canvas?.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false });
      if (!gl) return -1;
      const own = { gl, canvas };
      prepare(own);
      if (shown) {
        // The computer sleeps, or somebody else needs all of it. Later it comes back empty.
        canvas.addEventListener("webglcontextlost", event => event.preventDefault());
        canvas.addEventListener("webglcontextrestored", () => { if (all.includes(own)) { prepare(own); lost(); } });
      }
      const free = all.indexOf(null);
      if (free < 0) return all.push(own) - 1;
      all[free] = own;
      return free;
    },
    ui_closeGpu(number) {
      const { gl, canvas, pictures, words, letters, emoji } = all[number];
      for (const each of [...pictures.values(), words, letters, emoji]) gl.deleteTexture(each);
      if (canvas !== page.canvas) gl.getExtension("WEBGL_lose_context")?.loseContext();
      all[number] = null;
    },
    /// What draws, as a text that the program lets go of. How long it is is at `into`.
    ui_nameOf(number, into) {
      const { gl } = all[number];
      const name = encoder.encode(`WebGL, ${gl.getParameter(gl.getExtension("WEBGL_debug_renderer_info")?.UNMASKED_RENDERER_WEBGL ?? gl.RENDERER)}`);
      const at = page.room(name.length);
      page.bytes(at, name.length).set(name);
      new Int32Array(page.memory.buffer, into >>> 0, 1)[0] = name.length;
      return at;
    },
    ui_renew(number, size, larger) {
      const own = all[number];
      own.letters = texture(own.gl, 1, own.letters, own.gl.R8, size, size, own.gl.LINEAR);
      own.emoji = texture(own.gl, 2, own.emoji, own.gl.RGBA8, larger, larger, own.gl.LINEAR);
    },
    ui_put(number, colored, x, y, width, height, points) {
      const { gl } = all[number];
      gl.activeTexture(gl.TEXTURE1 + colored);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, x, y, width, height, colored ? gl.RGBA : gl.RED, gl.UNSIGNED_BYTE, page.bytes(points, width * height * (colored ? 4 : 1)));
    },
    /// Takes the points of a picture, which has the number `place`.
    ui_load(number, place, width, height, points) {
      const { gl, pictures } = all[number];
      pictures.set(place, texture(gl, 3, pictures.get(place) ?? null, gl.RGBA8, width, height, gl.LINEAR));
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, page.bytes(points, width * height * 4));
    },
    ui_unload(number, place) {
      const { gl, pictures } = all[number];
      gl.deleteTexture(pictures.get(place) ?? null);
      pictures.delete(place);
    },
    /// Draws all quads. For each batch there are its first quad, how many it has, and the number of its picture. With `into`, it draws apart
    /// from the window, and puts the points there: blue, green, red and opacity, from the top.
    ui_draw(number, quads, count, numbers, numberCount, batches, batchCount, width, height, color, into) {
      const own = all[number];
      const { gl, uniform, canvas } = own;
      if (gl.isContextLost()) return;
      let frame = null;
      let target = null;
      if (into) {
        target = texture(gl, 3, null, gl.RGBA8, width, height, gl.NEAREST);
        frame = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, target, 0);
      } else if (canvas.width !== width || canvas.height !== height) {
        // Only here, because this empties it.
        canvas.width = width;
        canvas.height = height;
      }
      gl.viewport(0, 0, width, height);
      gl.clearColor((color >> 16 & 255) / 255, (color >> 8 & 255) / 255, (color & 255) / 255, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      if (count > 0) {
        const row = Math.ceil(count * 20 / ACROSS);
        const rows = row + Math.ceil(numberCount / ACROSS);
        if (rows > own.rows) {
          own.rows = Math.ceil(rows * 1.5);
          own.words = texture(gl, 0, own.words, gl.RGBA32UI, ACROSS / 4, own.rows, gl.NEAREST);
        }
        gl.activeTexture(gl.TEXTURE0);
        fill(gl, 0, quads, count * 20);
        if (numberCount > 0) fill(gl, row, numbers, numberCount);
        gl.uniform2f(uniform.size, width, height);
        gl.uniform1i(uniform.numbers, row * ACROSS);
        gl.activeTexture(gl.TEXTURE3);
        const each = new Int32Array(page.memory.buffer, batches >>> 0, batchCount * 3);
        for (let i = 0; i < each.length; i += 3) {
          // Nothing may be drawn with the picture that is drawn to.
          gl.bindTexture(gl.TEXTURE_2D, each[i + 2] < 0 ? own.emoji : own.pictures.get(each[i + 2]) ?? own.emoji);
          gl.uniform1i(uniform.first, each[i]);
          gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, each[i + 1]);
        }
      }
      if (!into) return;
      const points = new Uint8Array(width * height * 4);
      gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, points);
      const result = page.bytes(into, points.length);
      for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
          const [from, to] = [((height - 1 - y) * width + x) * 4, (y * width + x) * 4];
          [result[to], result[to + 1], result[to + 2], result[to + 3]] = [points[from + 2], points[from + 1], points[from], points[from + 3]];
        }
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.deleteFramebuffer(frame);
      gl.deleteTexture(target);
    },
  };
  return env;
}
