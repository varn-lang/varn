pub mod advanced;
pub mod arith;
pub(crate) mod arith_big;
pub mod calls;
pub mod class;
pub(crate) mod closures;
pub mod collections;
pub mod compare;
pub(crate) mod conform;
pub mod contract;
mod contract_natives;
pub mod convert;
pub mod ctx;
pub(crate) mod ctx_csv;
pub(crate) mod ctx_frames;
pub(crate) mod ctx_gc;
pub(crate) mod ctx_gc_stack;
pub(crate) mod ctx_json;
pub(crate) mod ctx_modules;
pub(crate) mod ctx_profiling;
pub mod ctx_tasks;
pub(crate) mod decode;
pub mod driver;
pub mod engine;
pub(crate) mod enum_values;
pub(crate) mod enum_variants;
pub mod exceptions;
pub mod fetch;
pub mod frame_ctrl;
pub(crate) mod host;
pub(crate) mod host_tasks;
pub mod intrinsics;
pub(crate) mod jit_helpers;
pub(crate) mod map_keys;
pub mod method_args;
pub mod method_bind;
pub(crate) mod module_freeze;
pub mod modules;
pub mod ops;
pub mod props;
pub mod scheduler;
pub mod strings;
pub(crate) mod value_hash;
pub(crate) mod value_views;
use crate::value::VmValue;
pub use ctx::ExecCtx;

pub enum VmSuspend {
    Yield {
        value: VmValue,
        dest_reg: u8,
    },
    Await {
        cell: std::rc::Rc<crate::task::TaskCell>,
        dest_reg: u16,
    },
    DebugBreak,
}
