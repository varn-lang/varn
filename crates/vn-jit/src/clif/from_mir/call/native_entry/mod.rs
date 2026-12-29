mod direct;
mod frames;
mod generator;
mod marshal;
mod native;
mod recursive;

pub(crate) use direct::{emit_direct, DirectCall};
use frames::*;
pub(crate) use generator::emit_generator_resume;
use marshal::*;
pub(crate) use native::{emit, NativeCall};
pub(crate) use recursive::emit_self_call;
