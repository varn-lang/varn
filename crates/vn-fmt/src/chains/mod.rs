mod predicates;
mod scanner;

pub use predicates::{wraps_after_arrow, wraps_after_assign};
pub use scanner::Scanner;

use std::collections::{HashMap, HashSet};
use vn_core::ast::ExprKind;
use vn_core::BinOp;

#[derive(Clone, Debug)]
pub enum ChainKind {
    Operators(Vec<usize>),
    Pipeline(Vec<usize>),
    Members(Vec<usize>),
    Ternary {
        question: usize,
        colon: usize,
        trailing_question: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Chain {
    pub end: usize,
    pub kind: ChainKind,
}

pub struct Shapes {
    pub chains: HashMap<usize, Vec<Chain>>,
    pub assigns: HashMap<usize, usize>,
    pub ternary: HashSet<usize>,
}

pub(super) fn class_of(kind: &ExprKind) -> Option<u32> {
    match kind {
        ExprKind::Logical { op, .. } => Some(100 + *op as u32),
        ExprKind::Binary { op, .. } => match op {
            BinOp::Add | BinOp::Sub => Some(1),
            BinOp::Mul | BinOp::Div | BinOp::Mod => Some(2),
            BinOp::BitAnd => Some(10),
            BinOp::BitOr => Some(11),
            BinOp::BitXor => Some(12),
            BinOp::Shl | BinOp::Shr | BinOp::Ushr => Some(13),
            BinOp::Pow
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::In => Some(20 + *op as u32),
        },
        ExprKind::Pipeline { .. } => Some(200),
        ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::StrLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Identifier { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ImportMeta(_)
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Tuple { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Member { .. }
        | ExprKind::Call { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Range { .. }
        | ExprKind::NonNull { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Satisfies { .. }
        | ExprKind::ClassExpr { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    }
}

pub(super) fn chainable(class: u32) -> bool {
    !(20..100).contains(&class)
}

pub(super) fn left_of(kind: &ExprKind) -> Option<vn_core::ast::ExprId> {
    if let ExprKind::Binary { left, .. }
    | ExprKind::Logical { left, .. }
    | ExprKind::Pipeline { left, .. } = kind
    {
        Some(*left)
    } else {
        None
    }
}

pub(super) fn descend(kind: &ExprKind) -> Option<vn_core::ast::ExprId> {
    match kind {
        ExprKind::Call { callee, .. } => Some(*callee),
        ExprKind::Member { object, .. } => Some(*object),
        ExprKind::NonNull { expression } => Some(*expression),
        ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::StrLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Identifier { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ImportMeta(_)
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Tuple { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Logical { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Pipeline { .. }
        | ExprKind::Range { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Satisfies { .. }
        | ExprKind::ClassExpr { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    }
}
