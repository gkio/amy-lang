#!/usr/bin/env python3
"""Writes tests/cases/math_reference.amy: what the functions of "math" should return.

Nothing in here uses a C library. All results are worked out with 420 digits, from the series of each function, and
rounded once at the end. So they are as exact as an f64 can be.
"""
import math
import pathlib
import sys
from decimal import Decimal as D, getcontext

getcontext().prec = 420
SMALL = D(10) ** -410


def arctan(x):
    if x < 0:
        return -arctan(-x)
    halved = 0
    while x > D("0.05"):
        x = x / (1 + (1 + x * x).sqrt())
        halved += 1
    total, power, n = D(0), x, 1
    while abs(power) > SMALL:
        total += power / n if n % 4 == 1 else -power / n
        power, n = power * x * x, n + 2
    return total * 2**halved


PI = 16 * arctan(D(1) / 5) - 4 * arctan(D(1) / 239)


def sine(x):
    x %= 2 * PI
    total, part, n = D(0), x, 1
    while abs(part) > SMALL:
        total += part
        part, n = -part * x * x / ((n + 1) * (n + 2)), n + 2
    return total


def cosine(x):
    return sine(x + PI / 2)


def arcsine(x):
    return PI / 2 * x if abs(x) == 1 else arctan(x / (1 - x * x).sqrt())


def arctan2(y, x):
    if x > 0:
        return arctan(y / x)
    if x == 0:
        return PI / 2 if y > 0 else -PI / 2
    return arctan(y / x) + (PI if y >= 0 else -PI)


FUNCTIONS = {
    "sin": sine,
    "cos": cosine,
    "tan": lambda x: sine(x) / cosine(x),
    "asin": arcsine,
    "acos": lambda x: PI / 2 - arcsine(x),
    "atan": arctan,
    "atan2": arctan2,
    "sqrt": lambda x: x.sqrt(),
    "pow": lambda x, y: (y * x.ln()).exp(),
    "exp": lambda x: x.exp(),
    "log": lambda x: x.ln(),
    "hypot": lambda x, y: (x * x + y * y).sqrt(),
}

# How far off a result may be, in units of 2**-52 of its size. Two such units are at most one step between numbers with
# a fraction for all but the smallest. The libraries promise about one step for most, and `sqrt` has to be exact.
MOST = {"sin": 2, "cos": 2, "tan": 2, "asin": 2, "acos": 2, "atan": 2, "atan2": 2, "sqrt": 0.5, "pow": 2, "exp": 2, "log": 2, "hypot": 2}

ANGLES = [1e-300, 1e-9, 0.1, 0.5, 1.0, math.pi / 6, math.pi / 4, math.pi / 2, 2.0, 3.0, math.pi, 4.0, 5.5, 2 * math.pi, 100.0, 12345.678, 1e6, 1e15, 1e22, 1.7976931348623157e308]
ANGLES += [-x for x in ANGLES[2:8]]
UNIT = [0.0, 1e-300, 1e-9, 0.1, 0.3, 0.5, 0.7071067811865476, 0.9, 0.999999999, 1.0]
UNIT += [-x for x in UNIT[1:]]
SIZES = [5e-324, 1e-300, 1e-9, 0.1, 0.5, 1.0, 2.0, math.e, 10.0, 123456.789, 1e100, 1.7976931348623157e308]
POINTS = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (0.1, 5.0), (5.0, 0.1), (3.0, -4.0), (1e-300, 1.0), (1.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (1e300, 1e-300)]
INPUTS = {
    "sin": ANGLES,
    "cos": ANGLES,
    "tan": ANGLES,
    "asin": UNIT,
    "acos": UNIT,
    "atan": [0.0] + SIZES + [-x for x in SIZES],
    "atan2": POINTS,
    "sqrt": [0.0, 4.0] + SIZES,
    "pow": [(2.0, 10.0), (2.0, 0.5), (2.0, -1074.0), (10.0, 308.0), (0.1, 3.0), (1.0000001, 1e7), (0.5, 1000.0), (123.456, -7.89), (9.0, 0.5), (7.0, 0.0)],
    "exp": [0.0, 1e-300, 1e-9, 0.1, 1.0, 10.0, 100.0, 709.7, -1.0, -10.0, -700.0],
    "log": SIZES,
    "hypot": [(3.0, 4.0), (1e200, 1e200), (1e-200, 1e-200), (1.0, 1e-9), (0.1, 0.2), (5e-324, 0.0), (1e308, 1e308)],
}


def text(x):
    out = repr(x)
    return out if any(c in out for c in ".n") or "e" in out else out + ".0"


def line(name, given):
    given = given if isinstance(given, tuple) else (given,)
    want = float(FUNCTIONS[name](*map(D, given)))
    y = f", y: {text(given[1])}" if len(given) == 2 else ""
    return f"  {{ f: F.{name}, x: {text(given[0])}{y}, want: {text(want)} }},"


def program():
    names = list(FUNCTIONS)
    calls = "\n".join(f"  if (f == F.{n}) return {n}(x{', y' if n in ('atan2', 'pow', 'hypot') else ''})" for n in names)
    cases = "\n".join(line(name, given) for name in names for given in INPUTS[name])
    expected = "\n".join(f"//= {name} {len(INPUTS[name])} right" for name in names)
    return f"""// Compares "math" with results that have 420 digits before they are rounded. Made by tests/math/reference.py.
import {{ abs, {", ".join(names)} }} from "math"
import {{ args }} from "process"

enum F {{ {", ".join(names)} }}
struct Case {{ f: F, x: f64, y: f64 = 0.0, want: f64 }}
const names = [{", ".join(f'"{n}"' for n in names)}]
/// How far off a result may be, in units of 2^-52 of its size.
const most: f64[] = [{", ".join(text(float(MOST[n])) for n in names)}]
const cases: Case[] = [
{cases}
]

function call(f: F, x: f64, y: f64): f64 {{
{calls}
  return 0.0
}}

/// The error in such units. Below the smallest number that has all of its digits, the unit no longer shrinks.
function off(got: f64, want: f64): f64 {{
  if (got == want) return 0.0
  const size = abs(want) < 2.2250738585072014e-308 ? 2.2250738585072014e-308 : abs(want)
  return abs(got - want) / size * 4503599627370496.0
}}

// With an argument, it also says how far off the worst result is.
const wordy = args().length > 0
for (let i = 0; i < names.length; i++) {{
  let count = 0
  let right = 0
  let worst = 0.0
  for (const c of cases) {{
    if (c.f as i64 != i) continue
    const error = off(call(c.f, c.x, c.y), c.want)
    count++
    if (error <= most[i]) right++
    else print(`${{names[i]}}(${{c.x}}, ${{c.y}}) is ${{call(c.f, c.x, c.y)}} and not ${{c.want}}`)
    if (error > worst) worst = error
  }}
  print(`${{names[i]}} ${{count}} ${{right == count ? "right" : "WRONG"}}${{wordy ? ", at most " + worst.toString() + " units off" : ""}}`)
}}
{expected}
"""


def plain():
    """One case a line, for benchmarks/game/run.py."""
    for name, function in FUNCTIONS.items():
        for given in INPUTS[name]:
            x, y = given if isinstance(given, tuple) else (given, 0.0)
            print(name, repr(x), repr(y), repr(float(function(*map(D, given if isinstance(given, tuple) else (given,))))))


if __name__ == "__main__" and "plain" in sys.argv:
    plain()
elif __name__ == "__main__":
    target = pathlib.Path(__file__).parents[1] / "cases" / "math_reference.amy"
    target.write_text(program())
