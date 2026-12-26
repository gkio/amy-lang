# A video editor, in Amy, Electron and Tauri

3,866 elements, about 150 of them always moving, in a window that the desktop shines through. No program has any logic: only elements and one style sheet. `make.py` writes both out of `editor.amy` as a page for the other two.

| | Amy | Electron 45.8 | Tauri 2.13 |
| --- | --- | --- | --- |
| Until the window is there | **514, 613 ms** | 909, 1,185 ms | 841, 1,063 ms |
| Processor time of the first 3 seconds | **0.7 s** | 5.0 s | 1.9 s |
| Processor time in a second of motion | **137 ms** | 1,444 ms | 354 ms |
| Instructions in a second of motion | **331 M** | 5,846 M | 2,034 M |
| Graphics processor in a second, with that of the window server | 350, 594 ms | 431, 478 ms | **375, 427 ms** |
| Memory of all processes | 150, 163 MB | 567 MB | 155 MB |
| Program | **1.4 MB** | 254 MB | 5.1 MB, with the WebKit of the system |

Two runs of each, in turns, on an M1 Max with macOS 27.3 on 26 December 2026, while other work kept the computer very busy (load 80 to 150): look at how they relate. Tauri leaves its motion to the window server of macOS, so the graphics time of that is
counted for all, less what it was before the start. That number is rough. Amy showed 120 pictures in each second, counted by the program. How many the others showed was not measured.

```
python3 make.py                                    # scene.amy and web/index.html
amy build editor.amy -o /tmp/editor
swiftc -O measure.swift -o /tmp/measure
/tmp/measure 5 picture.png /tmp/editor             # in this folder, since the pictures are in web/
/tmp/measure 5 picture.png Electron.app/Contents/MacOS/Electron $PWD/electron
/tmp/measure 5 picture.png editor-tauri
```

The picture and the strips are cut out of the design. They show "Tears of Steel", (CC) Blender Foundation, mango.blender.org.
