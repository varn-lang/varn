pub mod clif;

pub use clif::isa_identity;
pub use cranelift_codegen::isa::OwnedTargetIsa;

use std::sync::atomic::Ordering;
use vn_jit_image::stats::record;
use vn_jit_image::{
    install, CodeImage, CompileOutcome, CompileRecord, Compiled, EpochSource, JitHelpers, JIT_STATS,
};
use vn_types::FunctionProto;
use vn_types::VmValue;

fn fn_name(proto: &FunctionProto) -> String {
    proto.name.as_deref().unwrap_or("<module>").to_owned()
}

pub fn compile(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: JitHelpers,
    epochs: &dyn EpochSource,
    kind: vn_types::mir::CompileKind,
) -> Result<Compiled, String> {
    let image = lower(proto, constants, helpers, kind)?;
    install(&image, proto, constants, helpers, epochs)
}

pub fn lower(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: JitHelpers,
    kind: vn_types::mir::CompileKind,
) -> Result<CodeImage, String> {
    if clif::enabled()
        && let Ok(isa) = clif::shared_isa()
    {
        let _timed = vn_jit_image::timeline::span(vn_jit_image::timeline::Stage::Lower);
        let start = std::time::Instant::now();
        let res = clif::lower::try_compile(proto, constants, &helpers, isa, kind, None);
        let elapsed = start.elapsed().as_nanos() as u64;
        let words = proto.chunk.code.len();
        match &res {
            Ok(image) => {
                if clif::trace() {
                    eprintln!("CLIF ROUTE {:?}", proto.name);
                }
                JIT_STATS.compile_success.fetch_add(1, Ordering::Relaxed);
                JIT_STATS
                    .total_compile_time_ns
                    .fetch_add(elapsed, Ordering::Relaxed);
                JIT_STATS
                    .total_code_size_bytes
                    .fetch_add(image.code_len() as u64, Ordering::Relaxed);
                record(|| CompileRecord {
                    name: fn_name(proto),
                    words,
                    outcome: CompileOutcome::Routed,
                    compile_ns: elapsed,
                });
            }
            Err(e) => {
                if clif::trace() {
                    eprintln!("CLIF BAIL  {:?}: {e}", proto.name);
                }
                JIT_STATS.compile_fail.fetch_add(1, Ordering::Relaxed);
                JIT_STATS
                    .total_compile_time_ns
                    .fetch_add(elapsed, Ordering::Relaxed);
                record(|| CompileRecord {
                    name: fn_name(proto),
                    words,
                    outcome: CompileOutcome::Bailed(e.clone()),
                    compile_ns: elapsed,
                });
            }
        }
        return res;
    }

    Err("JIT disabled or unsupported proto".into())
}
