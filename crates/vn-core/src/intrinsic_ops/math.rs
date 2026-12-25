crate::named_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[repr(u8)]
    pub enum MathOp {
        Abs = 0x0 => "abs",
        Sqrt = 0x1 => "sqrt",
        Floor = 0x2 => "floor",
        Ceil = 0x3 => "ceil",
        Round = 0x4 => "round",
        Sin = 0x5 => "sin",
        Cos = 0x6 => "cos",
        Tan = 0x7 => "tan",
        Log = 0x8 => "log",
        Exp = 0x9 => "exp",
        Pow = 0xA => "pow",
        Min = 0xB => "min",
        Max = 0xC => "max",
    }
}

impl MathOp {
    pub const MODULE: &'static str = "std:math";

    pub const fn wire(self) -> u8 {
        self as u8
    }

    pub fn of_wire(wire: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.wire() == wire)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathArity {
    One,
    Two,
    AtLeastOne,
}

impl MathOp {
    pub const fn arity(self) -> MathArity {
        match self {
            Self::Abs
            | Self::Sqrt
            | Self::Floor
            | Self::Ceil
            | Self::Round
            | Self::Sin
            | Self::Cos
            | Self::Tan
            | Self::Log
            | Self::Exp => MathArity::One,
            Self::Pow => MathArity::Two,
            Self::Min | Self::Max => MathArity::AtLeastOne,
        }
    }

    pub const fn runs_direct_in_bytecode(self) -> bool {
        match self {
            Self::Abs | Self::Sqrt | Self::Floor | Self::Ceil => true,
            Self::Round
            | Self::Sin
            | Self::Cos
            | Self::Tan
            | Self::Log
            | Self::Exp
            | Self::Pow
            | Self::Min
            | Self::Max => false,
        }
    }

    pub fn apply(self, x: f64, rest: &[f64]) -> f64 {
        match self {
            Self::Abs => x.abs(),
            Self::Sqrt => x.sqrt(),
            Self::Floor => x.floor(),
            Self::Ceil => x.ceil(),
            Self::Round => x.round(),
            Self::Sin => x.sin(),
            Self::Cos => x.cos(),
            Self::Tan => x.tan(),
            Self::Log => x.ln(),
            Self::Exp => x.exp(),
            Self::Pow => crate::pow_float(x, rest.first().copied().unwrap_or(1.0)),
            Self::Min => rest.iter().fold(x, |acc, v| crate::fmin(acc, *v)),
            Self::Max => rest.iter().fold(x, |acc, v| crate::fmax(acc, *v)),
        }
    }
}
