/// What the machine code should be good at.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Fast,
    /// Is ready up to eight times sooner, and runs 2 to 50 times slower.
    Quick,
    /// Reports invalid memory accesses and leaks.
    Sanitized,
    /// Reports memory that two threads use at the same time although one of them changes it.
    Races,
    /// For `amy profile`: as fast as `Fast`, and says of its code where it comes from.
    Profiled,
    /// The same, but each copy that the library asks for is a call that can be watched, even of a known size.
    Traced,
    /// Like `Traced`, and each array writes behind its memory how much of that it uses. See `amy_use`.
    Sized,
    /// Like `Profiled`, and counts how often each function and loop runs, which costs some of the speed.
    Counted,
}

impl Mode {
    /// Whether the program checks itself while it runs, with a library of clang.
    pub fn checks(self) -> bool {
        matches!(self, Mode::Sanitized | Mode::Races)
    }

    pub fn is_observed(self) -> bool {
        matches!(self, Mode::Profiled | Mode::Traced | Mode::Sized | Mode::Counted)
    }

    /// Whether every block and every copy can be watched.
    pub fn shows_memory(self) -> bool {
        matches!(self, Mode::Traced | Mode::Sized)
    }

    /// Whether the program should run as fast as it can.
    pub fn is_fast(self) -> bool {
        self == Mode::Fast || self.is_observed()
    }
}
