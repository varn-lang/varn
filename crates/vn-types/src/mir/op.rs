use serde::{Deserialize, Serialize};
use vn_core::intrinsic_ops::math::{MathArity, MathOp};
use vn_core::op_id::KnownOp;
use vn_core::runtime_ops::RuntimeOp;
use vn_core::{ArrayStorage, IntKind, NumKind, ValueConv};

use super::MirProto;
use crate::register_meta::SlotKind;
use crate::ssa::{SsaOp, ValueId, Views};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewKind {
    Array(ArrayStorage),
    Bytes,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextRead {
    Code,
    Step,
    Letter,
}

impl TextRead {
    pub fn of_native(op_id: u64) -> Option<Self> {
        if op_id == KnownOp::StrCharCodeAt.id() {
            Some(TextRead::Code)
        } else if op_id == RuntimeOp::StrStep.id() {
            Some(TextRead::Step)
        } else if op_id == RuntimeOp::StrIndex.id() {
            Some(TextRead::Letter)
        } else {
            None
        }
    }
}

impl ViewKind {
    pub fn element(self) -> ArrayStorage {
        match self {
            ViewKind::Array(storage) => storage,
            ViewKind::Bytes | ViewKind::Text => ArrayStorage::U8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MirOp {
    Source(SsaOp),
    ArrayView {
        array: ValueId,
        kind: ViewKind,
    },
    RefreshView {
        view: ValueId,
        array: ValueId,
    },
    ElementLoad {
        view: ValueId,
        array: ValueId,
        index: ValueId,
        checked: bool,
    },
    ElementStore {
        view: ValueId,
        array: ValueId,
        index: ValueId,
        value: ValueId,
        checked: bool,
    },
    TextLoad {
        view: ValueId,
        text: ValueId,
        index: ValueId,
        read: TextRead,
    },
    Covers {
        guards: Vec<(ValueId, i64)>,
    },
    Forward {
        value: ValueId,
    },
}

impl MirOp {
    #[inline]
    pub fn source(&self) -> Option<&SsaOp> {
        match self {
            MirOp::Source(op) => Some(op),
            MirOp::ArrayView { .. }
            | MirOp::RefreshView { .. }
            | MirOp::ElementLoad { .. }
            | MirOp::ElementStore { .. }
            | MirOp::TextLoad { .. }
            | MirOp::Covers { .. }
            | MirOp::Forward { .. } => None,
        }
    }

    pub fn for_each_use_mut(&mut self, mut f: impl FnMut(&mut ValueId)) {
        match self {
            MirOp::Source(op) => op.for_each_use_mut(f),
            MirOp::ArrayView { array, .. } => f(array),
            MirOp::RefreshView { view, array } => {
                f(view);
                f(array);
            }
            MirOp::ElementLoad {
                view, array, index, ..
            } => {
                f(view);
                f(array);
                f(index);
            }
            MirOp::ElementStore {
                view,
                array,
                index,
                value,
                ..
            } => {
                f(view);
                f(array);
                f(index);
                f(value);
            }
            MirOp::TextLoad {
                view, text, index, ..
            } => {
                f(view);
                f(text);
                f(index);
            }
            MirOp::Covers { guards } => guards.iter_mut().for_each(|(view, _)| f(view)),
            MirOp::Forward { value } => f(value),
        }
    }

    pub fn for_each_use(&self, mut f: impl FnMut(ValueId)) {
        match self {
            MirOp::Source(op) => op.for_each_use(f),
            MirOp::ArrayView { array, .. } => f(*array),
            MirOp::RefreshView { view, array } => {
                f(*view);
                f(*array);
            }
            MirOp::Forward { value } => f(*value),
            MirOp::TextLoad {
                view, text, index, ..
            } => {
                f(*view);
                f(*text);
                f(*index);
            }
            MirOp::Covers { guards } => guards.iter().for_each(|(view, _)| f(*view)),
            MirOp::ElementLoad {
                view, array, index, ..
            } => {
                f(*view);
                f(*array);
                f(*index);
            }
            MirOp::ElementStore {
                view,
                array,
                index,
                value,
                ..
            } => {
                f(*view);
                f(*array);
                f(*index);
                f(*value);
            }
        }
    }
}

impl MirProto {
    pub fn keeps_views(&self, op: &MirOp) -> bool {
        match op {
            MirOp::Source(op) => match op.effects().views {
                Views::Kept => true,
                Views::Lost => false,
                Views::IfPlainMath => {
                    if let SsaOp::IntrinsicCall { args, wire, .. } = op {
                        self.plain_math(args, *wire).is_some()
                    } else {
                        false
                    }
                }
                Views::IfPlainConvert => {
                    if let SsaOp::Convert { operand, conv } = op {
                        self.plain_convert(*operand, *conv)
                    } else {
                        false
                    }
                }
            },
            MirOp::ArrayView { .. }
            | MirOp::RefreshView { .. }
            | MirOp::ElementLoad { .. }
            | MirOp::ElementStore { .. }
            | MirOp::TextLoad { .. }
            | MirOp::Covers { .. }
            | MirOp::Forward { .. } => true,
        }
    }

    pub fn may_collect(&self, op: &MirOp) -> bool {
        let allocation_free = matches!(
            op.source(),
            Some(
                SsaOp::ConstStr(_)
                    | SsaOp::ConstChar(_)
                    | SsaOp::ConstBigInt(_)
                    | SsaOp::ConstDecimal(_)
                    | SsaOp::ConstType(_)
                    | SsaOp::This
                    | SsaOp::SetFixedField {
                        access: vn_core::FieldAccess::Compact(_),
                        ..
                    }
            )
        );
        !allocation_free && !self.keeps_views(op)
    }

    pub fn plain_math(&self, args: &[ValueId], wire: u8) -> Option<MathOp> {
        let op = MathOp::of_wire(wire)?;
        let arity_fits = match op.arity() {
            MathArity::One => args.len() == 1,
            MathArity::Two => args.len() == 2,
            MathArity::AtLeastOne => !args.is_empty(),
        };
        let all_float = args
            .iter()
            .all(|arg| self.value_ty(*arg) == SlotKind::Float);
        (arity_fits && all_float).then_some(op)
    }

    pub fn is_certain_cast(&self, dest: Option<ValueId>) -> bool {
        dest.is_some_and(|dest| {
            self.facts
                .certain_casts
                .binary_search_by_key(&dest.0, |value| value.0)
                .is_ok()
        })
    }

    pub fn is_inline_convert(&self, operand: ValueId, conv: ValueConv) -> bool {
        conv == ValueConv::IntToFloat && self.value_ty(operand) == SlotKind::Int
    }

    pub fn inline_whole(&self, operand: ValueId, conv: ValueConv) -> bool {
        conv == ValueConv::FloatToInt && self.value_ty(operand) == SlotKind::Float
    }

    pub fn inline_narrow(&self, operand: ValueId, conv: ValueConv) -> Option<IntKind> {
        if self.value_ty(operand) != SlotKind::Int {
            return None;
        }
        match conv.narrowed()? {
            NumKind::Int(kind @ (IntKind::I8 | IntKind::I16 | IntKind::I32)) => Some(kind),
            NumKind::Int(kind @ (IntKind::U8 | IntKind::U16 | IntKind::U32)) => Some(kind),
            NumKind::Int(IntKind::U64) => Some(IntKind::U64),
            NumKind::Int(IntKind::I64) | NumKind::Float(_) => None,
        }
    }

    pub fn reinterprets(&self, operand: ValueId, conv: ValueConv) -> bool {
        matches!(
            (conv, self.value_ty(operand)),
            (ValueConv::U64ToBits | ValueConv::NarrowU64, SlotKind::U64)
                | (ValueConv::U64FromBits, SlotKind::Int)
        )
    }

    fn plain_convert(&self, operand: ValueId, conv: ValueConv) -> bool {
        self.is_inline_convert(operand, conv)
            || self.reinterprets(operand, conv)
            || self.inline_whole(operand, conv)
            || self.inline_narrow(operand, conv).is_some()
    }
}
