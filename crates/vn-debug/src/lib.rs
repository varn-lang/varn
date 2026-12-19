pub mod ast;
pub mod binds;
pub mod bytecode;
pub mod clif;
pub mod colors;
pub mod consts;
pub mod disasm;
pub mod error;
pub mod expr;
pub mod flags;
pub mod fmt;
pub mod layout;
pub mod loop_diagnostics;
mod loops;
pub mod machine;
pub mod mir;
pub mod modules;
pub mod phase;
pub mod phases;
mod provenance;
pub mod registry;
pub mod render;
pub mod report;
pub mod scope;
pub mod selection;
pub mod summary;
pub mod symbols;
pub mod tiers;
pub mod tir;
pub mod tokens;
pub mod typeloss;
pub mod walk;

pub use flags::{print_phases, DebugFlags};

pub fn resolved_copy(proto: &vn_types::FunctionProto) -> vn_types::FunctionProto {
    proto.clone()
}
