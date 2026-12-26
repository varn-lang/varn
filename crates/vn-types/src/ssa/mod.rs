use serde::{Deserialize, Serialize};

mod effects;
mod op;
mod operands;
mod operators;
mod uses;

pub use effects::{Effects, Views};
pub use op::{SsaOp, NOT_AN_INSTANCE, NOT_A_CLASS, NOT_OF_THIS_MODULE};
pub use operands::{SsaObjectSpreadPart, SsaSpread, SsaUpvalue, SsaVar};
pub use operators::{opcode_of_bin, select_bin, select_un, DynBinOp, DynUnOp, SsaBinOp, SsaUnOp};

pub mod generator_slot {
    pub const RESUME: u16 = 0;
    pub const NEXT: u16 = 1;
    pub const INPUT: u16 = 2;
    pub const FIRST_VALUE: u16 = 3;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ValueId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockId(pub u32);

impl std::fmt::Display for ValueId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::fmt::Display for BlockId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SsaTerm<V = ValueId, B = BlockId> {
    Return(Option<V>),
    Throw(V),
    Jump {
        target: B,
        args: Vec<V>,
    },
    Branch {
        cond: V,
        then_blk: B,
        then_args: Vec<V>,
        else_blk: B,
        else_args: Vec<V>,
    },
    Unreachable,
}
