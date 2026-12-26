//! The shapes in an `<svg>` as lines from place to place, worked out while compiling. So a program contains numbers and nothing
//! that reads paths. https://www.w3.org/TR/SVG2/paths.html

/// Lifts the pen between two lines.
pub(crate) const LIFT: f64 = -1e9;

#[derive(Default)]
pub(crate) struct Lines {
    pub(crate) points: Vec<f64>,
    at: (f64, f64),
    start: (f64, f64),
}

impl Lines {
    fn go(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        self.points.extend([x, y]);
    }

    fn lift(&mut self, x: f64, y: f64) {
        if !self.points.is_empty() {
            self.points.extend([LIFT, LIFT]);
        }
        self.start = (x, y);
        self.go(x, y);
    }

    fn bend(&mut self, a: (f64, f64), b: (f64, f64), to: (f64, f64)) {
        let from = self.at;
        for i in 1..=8 {
            let t = i as f64 / 8.0;
            let u = 1.0 - t;
            let on = |p: f64, q: f64, r: f64, s: f64| u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s;
            self.go(on(from.0, a.0, b.0, to.0), on(from.1, a.1, b.1, to.1));
        }
    }

    /// https://www.w3.org/TR/SVG2/implnote.html#ArcConversionEndpointToCenter
    fn arc(&mut self, [rx, ry, turn, large, sweep, x, y]: [f64; 7]) {
        let (x1, y1) = self.at;
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx == 0.0 || ry == 0.0 || (x1, y1) == (x, y) {
            return self.go(x, y);
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (dx, dy) = ((x1 - x) / 2.0, (y1 - y) / 2.0);
        let (px, py) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let too_small = (px / rx).powi(2) + (py / ry).powi(2);
        if too_small > 1.0 {
            (rx, ry) = (rx * too_small.sqrt(), ry * too_small.sqrt());
        }
        let below = (rx * py).powi(2) + (ry * px).powi(2);
        let root = (((rx * ry).powi(2) - below) / below).max(0.0).sqrt() * if (large != 0.0) == (sweep != 0.0) { -1.0 } else { 1.0 };
        let (cx, cy) = (root * rx * py / ry, -root * ry * px / rx);
        let (mx, my) = (cos * cx - sin * cy + (x1 + x) / 2.0, sin * cx + cos * cy + (y1 + y) / 2.0);
        let begin = ((py - cy) / ry).atan2((px - cx) / rx);
        let mut angle = ((-py - cy) / ry).atan2((-px - cx) / rx) - begin;
        let full = std::f64::consts::TAU;
        if sweep != 0.0 && angle < 0.0 {
            angle += full;
        } else if sweep == 0.0 && angle > 0.0 {
            angle -= full;
        }
        let steps = (angle.abs() / full * 24.0).ceil().max(2.0);
        for i in 1..=steps as usize {
            let (s, c) = (begin + angle * i as f64 / steps).sin_cos();
            self.go(cos * rx * c - sin * ry * s + mx, sin * rx * c + cos * ry * s + my);
        }
    }

    /// Follows the `d` of a `<path>`. Returns false if it is none.
    pub(crate) fn path(&mut self, d: &str) -> bool {
        let bytes = d.as_bytes();
        let (mut i, mut what) = (0, 0u8);
        let mut control = (0u8, (0.0, 0.0));
        loop {
            skip(bytes, &mut i);
            let Some(&byte) = bytes.get(i) else { return true };
            if byte.is_ascii_alphabetic() {
                what = byte;
                i += 1;
            } else if what == 0 || what.eq_ignore_ascii_case(&b'z') {
                return false;
            }
            let count = match what.to_ascii_uppercase() {
                b'M' | b'L' | b'T' => 2,
                b'H' | b'V' => 1,
                b'C' => 6,
                b'S' | b'Q' => 4,
                b'A' => 7,
                b'Z' => 0,
                _ => return false,
            };
            let mut n = [0.0; 7];
            for (k, n) in n.iter_mut().enumerate().take(count) {
                // Both flags of an arc can stand without anything between them.
                let Some(read) = number(bytes, &mut i, count == 7 && (k == 3 || k == 4)) else { return false };
                *n = read;
            }
            let from = self.at;
            let by = if what.is_ascii_lowercase() { from } else { (0.0, 0.0) };
            let place = |k: usize| (n[k] + by.0, n[k + 1] + by.1);
            // What the last curve ended with, on the other side.
            let mirrored = |kinds: &[u8]| if kinds.contains(&control.0) { (2.0 * from.0 - control.1.0, 2.0 * from.1 - control.1.1) } else { from };
            let kind = what.to_ascii_uppercase();
            let mut last = (kind, from);
            match kind {
                b'M' => {
                    let (x, y) = place(0);
                    self.lift(x, y);
                    // More of them are lines.
                    what = if what == b'm' { b'l' } else { b'L' };
                }
                b'L' => self.go(place(0).0, place(0).1),
                b'H' => self.go(n[0] + by.0, from.1),
                b'V' => self.go(from.0, n[0] + by.1),
                b'C' => {
                    self.bend(place(0), place(2), place(4));
                    last.1 = place(2);
                }
                b'S' => {
                    self.bend(mirrored(b"CS"), place(0), place(2));
                    last.1 = place(0);
                }
                b'Q' | b'T' => {
                    let (middle, to) = if kind == b'Q' { (place(0), place(2)) } else { (mirrored(b"QT"), place(0)) };
                    let third = |a: (f64, f64)| (a.0 + (middle.0 - a.0) * 2.0 / 3.0, a.1 + (middle.1 - a.1) * 2.0 / 3.0);
                    self.bend(third(from), third(to), to);
                    last.1 = middle;
                }
                b'A' => {
                    let (x, y) = place(5);
                    self.arc([n[0], n[1], n[2], n[3], n[4], x, y]);
                }
                _ => {
                    let (x, y) = self.start;
                    self.go(x, y);
                }
            }
            control = last;
        }
    }
}

fn skip(bytes: &[u8], i: &mut usize) {
    while bytes.get(*i).is_some_and(|b| b.is_ascii_whitespace() || *b == b',') {
        *i += 1;
    }
}

fn number(bytes: &[u8], i: &mut usize, flag: bool) -> Option<f64> {
    skip(bytes, i);
    let start = *i;
    if flag {
        *i += 1;
        return match bytes.get(start)? {
            b'0' => Some(0.0),
            b'1' => Some(1.0),
            _ => None,
        };
    }
    let mut dot = false;
    while let Some(&b) = bytes.get(*i) {
        let after_power = *i > start && matches!(bytes[*i - 1], b'e' | b'E');
        match b {
            b'0'..=b'9' => {}
            b'-' | b'+' if *i == start || after_power => {}
            b'.' if !dot => dot = true,
            b'e' | b'E' if *i > start => dot = true,
            _ => break,
        }
        *i += 1;
    }
    std::str::from_utf8(&bytes[start..*i]).ok()?.parse().ok().filter(|n: &f64| n.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that a path of an icon is made of ends where it should.
    #[test]
    fn paths() {
        for (d, x, y) in [
            ("M1 2l3-1.5.5.5", 4.5, 1.0),
            ("m2 2h4v4H1z", 2.0, 2.0),
            ("M0 0C1 0 2 1 2 2s1 2 2 2", 4.0, 4.0),
            ("M0 0Q1 0 1 1t2 1", 3.0, 2.0),
            ("M10 5a5 5 0 1110 0", 20.0, 5.0),
        ] {
            let mut lines = Lines::default();
            assert!(lines.path(d), "{d}");
            assert!((lines.at.0 - x).abs() < 1e-9 && (lines.at.1 - y).abs() < 1e-9, "{d}: {:?}", lines.at);
        }
        // Half a circle goes around on the right side.
        let mut lines = Lines::default();
        assert!(lines.path("M10 5a5 5 0 1110 0"));
        assert!(lines.points.chunks(2).all(|p| p[1] < 5.0001) && lines.points.chunks(2).any(|p| p[1] < 0.1));
        for d in ["1 2", "M1", "M0 0 L1 x", "M0 0z5", "M0 0a1 1 0 2 0 1 1"] {
            assert!(!Lines::default().path(d), "{d}");
        }
    }
}
