pub use vn_types::chunk::FunctionProto;

mod from_tir;
mod mir;
mod passes;
mod regalloc;
mod ssa;

pub use from_tir::{build_module, compile_module, line_starts_of, CompileMode};
pub use ssa::dump;
pub use ssa::ir;

#[derive(Debug)]
pub enum OptError {
    Unsupported(&'static str),
    InvalidTir(Vec<String>),
    Internal(String),
    OutOfRegisters { function: String, needed: usize },
}

pub const MAX_REGISTERS: usize = 256;

impl OptError {
    pub(crate) fn in_function(self, name: &str) -> Self {
        match self {
            Self::OutOfRegisters { needed, .. } => Self::OutOfRegisters {
                function: name.to_owned(),
                needed,
            },
            other @ (Self::Unsupported(_) | Self::InvalidTir(_) | Self::Internal(_)) => other,
        }
    }
}

impl std::fmt::Display for OptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "unsupported construct: {what}"),
            Self::InvalidTir(problems) => write!(f, "invalid TIR: {}", problems.join("; ")),
            Self::Internal(what) => write!(f, "internal compiler error: {what}"),
            Self::OutOfRegisters { function, needed } => write!(
                f,
                "function `{function}` needs {needed} registers but a function has at most {MAX_REGISTERS}: split it into smaller functions or take fewer parameters"
            ),
        }
    }
}
