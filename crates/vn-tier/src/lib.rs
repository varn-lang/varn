mod background;
mod code_cache;

pub use code_cache::{configure, jit_cache_mode, register_code_store, CodeStore};

use vn_jit_image::{EpochSource, JitHelpers};
use vn_types::{FunctionProto, VmValue};
use vn_vm::{Tiered, Tiering};

pub struct JitTiering;

pub static JIT_TIERING: JitTiering = JitTiering;

impl Tiering for JitTiering {
    fn tiers(&self) -> bool {
        true
    }

    fn eager(&self) -> bool {
        false
    }

    fn compile(
        &self,
        proto: &FunctionProto,
        constants: &[VmValue],
        helpers: JitHelpers,
        epochs: &dyn EpochSource,
        kind: vn_types::ssa::CompileKind,
        pending: Option<&dyn vn_types::PendingCompile>,
    ) -> Tiered {
        code_cache::compile(proto, constants, helpers, epochs, kind, pending)
    }
}
