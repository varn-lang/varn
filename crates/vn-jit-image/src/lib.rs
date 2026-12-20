pub mod config;
mod host_abi;
mod image;
mod key;
pub(crate) mod loop_hoist;
pub mod mem;
mod slow_call;
pub mod stack_roots;
pub mod stats;
pub mod timeline;

use std::any::Any;
use std::rc::Rc;
use vn_types::FunctionProto;
use vn_types::VmValue;

pub use config::{config, configure, JitConfig};
pub use host_abi::{
    JitArrayLayout, JitBufferLayout, JitCallLayout, JitFrameLayout, JitGetIndexArgs, JitHelpers,
    JitInstanceAlloc, JitInvokeVirtualArgs, JitObjectLayout, JitSetIndexArgs, JitSetPropertyArgs,
    JitStrLayout, JIT_HELPERS_VERSION, NATIVE_FRAMELESS, NATIVE_REST,
};
pub use image::{
    native_callable, patch_call, AbsSym, Activation, CodeImage, EpochSource, InstalledCode,
    NativeShape, Resolver, UnwindRecord,
};
pub use key::image_key;
pub use loop_hoist::{
    diagnose_loops, is_alloc_free_op, CacheSource, HoistCandidate, LoopDiagnostic,
};
pub use slow_call::SlowCall;
pub use stats::{CompileOutcome, CompileRecord, JitStats, JitStatsSnapshot, JIT_STATS};
pub use vn_types::JitFn;

pub const SIZE_GATE_WORDS: usize = 8192;

pub struct Compiled {
    pub entry: JitFn,
    pub native: usize,
    pub native_sig: u64,
    pub host: usize,
    pub loop_entries: Vec<u32>,
    pub code: Rc<dyn Any>,
}

pub fn install(
    image: &CodeImage,
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: JitHelpers,
    epochs: &dyn EpochSource,
) -> Result<Compiled, String> {
    let _timed = timeline::span(timeline::Stage::Install);
    let resolver = Resolver {
        helpers: &helpers,
        proto,
        constants,
        natives: &[],
        epoch: epochs.current_epoch(),
    };
    let art = image.install(&resolver, proto as *const FunctionProto as usize)?;
    let jit_fn: JitFn = unsafe { std::mem::transmute(art.entry) };
    let (native, native_sig) = art.native_entry(proto);
    Ok(Compiled {
        entry: jit_fn,
        native,
        native_sig,
        host: if native != 0 { art.host_entry() } else { 0 },
        loop_entries: image.loop_entries.clone(),
        code: Rc::new(art) as Rc<dyn Any>,
    })
}
