#!/usr/bin/env python3
"""Runs commands of AmyBrew in a terminal and shows what somebody sees there, also in between.

    screens.py LAB AMYBREW [--save FILE] [--size 80x40] [--color] [--frames] [--keys y] "install jq" "search sqlite" ...

It works in LAB itself, which has to be a disposable Homebrew as for transactions.py. Fails if something wraps or cannot be painted over."""
import argparse, fcntl, json, os, pty, re, select, struct, subprocess, sys, termios, time

# Only on a computer that is thrown away.
PREFIX = os.environ.get("LAB_PREFIX") if os.environ.get("GITHUB_ACTIONS") == "true" else None
SIGNS = re.compile(r"\x1b\[(\??)([\d;]*)([A-Za-z])")


class Screen:
    """As much of a terminal as AmyBrew uses. Lines that have left the screen cannot be reached any more, as in a real one."""

    def __init__(self, width, height):
        self.width, self.height, self.lines, self.x, self.y = width, height, [[]], 0, 0
        self.frames, self.times, self.wrong, self.style = [], [], [], ""

    def feed(self, text):
        at = 0
        while at < len(text):
            sign = SIGNS.match(text, at)
            if sign:
                self.sign(sign[1], sign[2], sign[3])
                at = sign.end()
                continue
            c = text[at]
            at += 1
            if c == "\n":
                self.y += 1
                while len(self.lines) <= self.y:
                    self.lines.append([])
            elif c == "\r":
                self.x = 0
            elif c == "\x1b":
                self.wrong.append(f"unknown sign {text[at:at + 8]!r}")
            else:
                if self.x >= self.width:
                    self.wrong.append(f"line {self.y + 1} is too long")
                line = self.lines[self.y]
                line.extend([" "] * (self.x - len(line)))
                line[self.x:self.x + 1] = [self.style + c + ("\x1b[0m" if self.style else "")]
                self.x += 1

    def sign(self, private, number, what):
        if what == "m":
            self.style = "" if number in ("", "0") else f"\x1b[{number}m"
        elif what == "A":
            self.y -= int(number or 1)
            if self.y < max(0, len(self.lines) - self.height):
                self.wrong.append("goes back to a line that has left the screen")
                self.y = max(0, len(self.lines) - self.height)
        elif what == "K":
            del self.lines[self.y][self.x:]
        elif what == "J":
            del self.lines[self.y][self.x:], self.lines[self.y + 1:]
        elif what == "l" and private and number == "2026":
            self.frames.append(self.text())
            self.times.append(time.time())
        elif not (what == "h" and private and number == "2026"):
            self.wrong.append(f"unknown sign {private}{number}{what}")

    def text(self):
        return "\n".join("".join(line).rstrip() for line in self.lines).rstrip("\n")


def look(lab, program, words, size, keys="", color=False, term="xterm-256color"):
    """The screen at the end, and the status."""
    controller, terminal = pty.openpty()
    fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", size[1], size[0], 0, 0))
    more = f"TERM={term} AMYBREW_PREFIX={PREFIX or lab + "/prefix"} AMYBREW_EXPLAIN=1 " + ("COLORTERM=truecolor" if color else "HOMEBREW_NO_COLOR=1")
    child = subprocess.Popen([f"{lab}/brew-lab", *words], stdin=terminal, stdout=terminal, stderr=subprocess.PIPE, env=dict(os.environ, LAB_BIN=program, LAB_ENV=more))
    screen, rest, until = Screen(*size), b"", time.time() + 60
    # The terminal stays open here until all is read: macOS throws away what is left when the last program closes it.
    while time.time() < until:
        over = child.poll() is not None
        piece = os.read(controller, 65536) if select.select([controller], [], [], 0 if over else 0.02)[0] else b""
        if over and not piece:
            break
        rest += piece
        if keys and b"[y/n] " in rest:
            os.write(controller, keys.encode())
            keys = ""
        # Characters and signs that are only half here wait for the rest.
        whole = rest if over else rest[:max(rest.rfind(b"\n"), rest.rfind(b"l"), rest.rfind(b" ")) + 1]
        screen.feed(whole.decode(errors="replace").replace("\r\n", "\n\r"))
        rest = rest[len(whole):]
    child.kill()
    errors = child.stderr.read().decode()
    os.close(terminal)
    os.close(controller)
    return screen, child.wait(), errors


if __name__ == "__main__":
    options = argparse.ArgumentParser()
    options.add_argument("lab"), options.add_argument("amybrew"), options.add_argument("commands", nargs="+")
    options.add_argument("--size", default="80x40"), options.add_argument("--keys", default=""), options.add_argument("--save")
    options.add_argument("--color", action="store_true"), options.add_argument("--frames", action="store_true"), options.add_argument("--term", default="xterm-256color")
    given = options.parse_args()
    lab, bad, saved = os.path.realpath(given.lab), 0, []
    assert lab.startswith(("/private/tmp/", "/private/var/")), "this is no disposable Homebrew"
    for command in given.commands:
        began = time.time()
        screen, status, errors = look(lab, os.path.realpath(given.amybrew), command.split(), tuple(map(int, given.size.split("x"))), given.keys, given.color, given.term)
        frames = [[round(at - began, 3), frame] for at, frame in zip(screen.times, screen.frames)]
        saved.append({"command": command, "frames": frames + [[round(time.time() - began, 3), screen.text()]]})
        if given.frames:
            few = screen.frames[:: max(1, len(screen.frames) // 4)]
            print("\n".join(f"$ amybrew {command}   (picture {i + 1} of {len(few)}, from {len(screen.frames)})\n{frame}\n" for i, frame in enumerate(few)))
        print(f"$ amybrew {command}\n{screen.text()}\n[status {status}{'' if 'done without brew' in errors else ', ' + errors.strip()}]\n", flush=True)
        # What brew draws is not for this program to judge.
        if "done without brew" in errors:
            for wrong in sorted(set(screen.wrong)):
                print(f"WRONG: {wrong}")
            bad += bool(screen.wrong)
    if given.save:
        json.dump(saved, open(given.save, "w"), ensure_ascii=False)
    sys.exit(bad > 0)
