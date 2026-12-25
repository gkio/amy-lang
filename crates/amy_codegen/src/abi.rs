//! How C passes structs: in registers, on the stack, or by their address. LLVM leaves that to whoever makes its code, and
//! each processor has rules of its own. The same goes for what C returns.
//!
//! These are the [rules for x86-64](https://gitlab.com/x86-psABIs/x86-64-ABI) outside of Windows, and those
//! [for ARM](https://github.com/ARM-software/abi-aa/blob/main/aapcs64/aapcs64.rst), which Apple has changed only for what
//! goes on the stack.

use amy_common::target::Target;

/// Whose rules count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rules {
    X86,
    Arm,
    Apple,
}

impl Rules {
    pub fn of(target: Target) -> Rules {
        match (target.arm, target.linux()) {
            (false, _) => Rules::X86,
            (true, true) => Rules::Arm,
            (true, false) => Rules::Apple,
        }
    }
}

/// A number in a struct: where it is, how large, and whether it is a float.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub at: u64,
    pub size: u64,
    pub float: bool,
}

#[derive(Debug, PartialEq)]
pub enum Way {
    /// Each of these parts in a register of its own.
    Registers(Vec<Leaf>),
    /// A copy on the stack, where the function looks for it.
    Stack,
    /// The address of a copy. For a result, the address of where it should be.
    Address,
}

/// The registers for arguments that are left on x86-64, for whole numbers and for floats. On ARM, LLVM counts.
pub struct Left {
    whole: usize,
    float: usize,
}

impl Left {
    /// `by_address` says that the result has an address, which takes one as well.
    pub fn new(by_address: bool) -> Left {
        Left { whole: 6 - by_address as usize, float: 8 }
    }

    /// Takes one for a number.
    pub fn take(&mut self, float: bool) {
        let left = if float { &mut self.float } else { &mut self.whole };
        *left = left.saturating_sub(1);
    }
}

/// How a struct of `size` bytes with these numbers goes to a function. Of one that is larger than `MOST`, nobody has to
/// know the numbers.
pub fn argument(rules: Rules, leaves: &[Leaf], size: u64, left: &mut Left) -> Way {
    let parts = match parts(rules, leaves, size) {
        Some(parts) => parts,
        None if rules == Rules::X86 => return Way::Stack,
        None => return Way::Address,
    };
    if rules == Rules::X86 {
        let float = parts.iter().filter(|part| part.float).count();
        // All of it or nothing.
        if float > left.float || parts.len() - float > left.whole {
            return Way::Stack;
        }
        parts.iter().for_each(|part| left.take(part.float));
    }
    Way::Registers(parts)
}

/// How it comes back.
pub fn result(rules: Rules, leaves: &[Leaf], size: u64) -> Way {
    parts(rules, leaves, size).map_or(Way::Address, Way::Registers)
}

/// Only says where a parameter goes, and is no part of its type.
pub const ALIGNED: &str = " alignstack(8)";

/// The size of the largest struct that can be in registers: four `f64` on ARM.
pub const MOST: u64 = 32;

/// What goes in a register each, if there are enough for a struct like this.
fn parts(rules: Rules, leaves: &[Leaf], size: u64) -> Option<Vec<Leaf>> {
    if size > MOST {
        return None;
    }
    let arm = rules != Rules::X86;
    let same = leaves.iter().all(|leaf| leaf.float && leaf.size == leaves[0].size);
    if arm && same && leaves.len() <= 4 {
        return Some(leaves.to_vec());
    }
    if size > 16 {
        return None;
    }
    let eight = |at: u64| Leaf {
        at,
        size: (size - at).min(8),
        // On x86-64, eight bytes with nothing but floats in them.
        float: !arm && leaves.iter().filter(|leaf| leaf.at / 8 == at / 8).all(|leaf| leaf.float),
    };
    Some((0..size).step_by(8).map(eight).collect())
}

impl Way {
    /// The LLVM types of the parameters it takes, for a struct of this size and alignment.
    pub fn parameters(&self, rules: Rules, size: u64, align: u64) -> Vec<String> {
        match self {
            // On ARM, they are all in registers or all on the stack, and only an array says that.
            Way::Registers(parts) if rules != Rules::X86 && (parts[0].float || parts.len() > 1) => {
                // On the stack, floats are next to each other, and what follows starts at the next eight bytes.
                let stack = if rules == Rules::Arm && parts[0].float { ALIGNED } else { "" };
                vec![format!("[{} x {}]{stack}", parts.len(), parts[0].register())]
            }
            Way::Registers(parts) => parts.iter().map(|part| part.register().to_string()).collect(),
            Way::Stack => vec![format!("ptr byval([{size} x i8]) align {}", align.max(8))],
            Way::Address => vec!["ptr".into()],
        }
    }

    /// The LLVM type of a result.
    pub fn returned(&self) -> String {
        match self {
            Way::Registers(parts) if let [part] = parts[..] => part.register().into(),
            Way::Registers(parts) => format!("{{ {} }}", parts.iter().map(|part| part.register()).collect::<Vec<_>>().join(", ")),
            _ => "void".into(),
        }
    }
}

impl Leaf {
    /// The LLVM type that has the register.
    fn register(self) -> &'static str {
        match (self.float, self.size) {
            (true, 4) => "float",
            // Or two of four bytes: only the bits count.
            (true, _) => "double",
            (false, _) => "i64",
        }
    }
}
