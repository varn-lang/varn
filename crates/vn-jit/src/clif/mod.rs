pub mod abi;
pub(crate) mod alloc;
pub mod debug;
pub(crate) mod emit;
pub(crate) mod fields;
pub(crate) mod floats;
pub(crate) mod from_mir;
pub(crate) mod generic;
pub(crate) mod homes;
pub(crate) mod live_ranges;
pub mod lower;
pub(crate) mod native_abi;
pub(crate) mod piece;
pub mod reloc;

use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::Function;
use cranelift_codegen::isa::{OwnedTargetIsa, TargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::Context;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;

pub fn enabled() -> bool {
    vn_jit_image::config::config().enabled
}

pub fn trace() -> bool {
    vn_jit_image::config::config().trace
}

pub fn shared_isa() -> Result<&'static OwnedTargetIsa, String> {
    static ISA: OnceLock<Result<OwnedTargetIsa, String>> = OnceLock::new();
    ISA.get_or_init(|| {
        let _timed = vn_jit_image::timeline::span(vn_jit_image::timeline::Stage::Isa);
        host_isa()
    })
    .as_ref()
    .map_err(|e| e.clone())
}

pub fn isa_identity() -> u64 {
    static ID: OnceLock<u64> = OnceLock::new();
    *ID.get_or_init(|| match shared_isa() {
        Ok(isa) => {
            let mut text = isa.triple().to_string();
            for v in isa.flags().iter().chain(isa.isa_flags()) {
                text.push_str(&format!(";{v}"));
            }
            text.push_str(&format!(
                ";{}",
                vn_jit_image::config::config().codegen_fingerprint()
            ));
            vn_core::fingerprint::fingerprint(text.as_bytes())
        }
        Err(_) => 0,
    })
}

pub fn aot_isa(
    triple: Option<&str>,
    level: vn_core::cpu_level::CpuLevel,
) -> Result<OwnedTargetIsa, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    flags
        .set("enable_verifier", "true")
        .map_err(|e| e.to_string())?;
    flags
        .set("preserve_frame_pointers", "true")
        .map_err(|e| e.to_string())?;
    let mut isa_builder = match triple {
        Some(triple) => {
            cranelift_codegen::isa::lookup_by_name(triple).map_err(|e| format!("{triple}: {e}"))?
        }
        None => cranelift_native::builder_with_options(false).map_err(|e| e.to_string())?,
    };
    let is_x86_64 = isa_builder.triple().architecture == target_lexicon::Architecture::X86_64;
    if !is_x86_64 && level != vn_core::cpu_level::CpuLevel::Baseline {
        return Err(format!(
            "cpu level {} applies to x86-64 only, not to {}",
            level.name(),
            isa_builder.triple()
        ));
    }
    if is_x86_64 {
        for flag in level.x86_flags() {
            isa_builder.enable(flag).map_err(|e| e.to_string())?;
        }
    }
    isa_builder
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())
}

pub fn target_identity(isa: &OwnedTargetIsa) -> String {
    let mut text = isa.triple().to_string();
    for v in isa.flags().iter().chain(isa.isa_flags()) {
        text.push_str(&format!(";{v}"));
    }
    text
}

pub fn host_isa() -> Result<OwnedTargetIsa, String> {
    let mut flags = settings::builder();
    let config = vn_jit_image::config::config();
    flags
        .set("opt_level", config.opt_level)
        .map_err(|e| e.to_string())?;

    let verify = config.verify || cfg!(debug_assertions);
    flags
        .set("enable_verifier", if verify { "true" } else { "false" })
        .map_err(|e| e.to_string())?;
    flags
        .set("preserve_frame_pointers", "true")
        .map_err(|e| e.to_string())?;
    let isa_builder = cranelift_native::builder_with_options(true).map_err(|e| e.to_string())?;
    isa_builder
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())
}

pub(crate) fn with_ctx<R>(
    func: Function,
    isa: &dyn TargetIsa,
    take: impl FnOnce(&cranelift_codegen::CompiledCode) -> Result<R, String>,
) -> Result<R, String> {
    let mut ctx = Context::for_function(func);
    compile_in(&mut ctx, isa, take)
}

fn generate(
    ctx: &mut Context,
    isa: &dyn TargetIsa,
) -> cranelift_codegen::CodegenResult<cranelift_codegen::CompiledCode> {
    let mut control = ControlPlane::default();
    ctx.verify_if(isa)?;
    ctx.optimize(isa, &mut control)?;
    live_ranges::narrow(&mut ctx.func);
    ctx.verify_if(isa)?;
    let stencil = isa.compile_function(
        &ctx.func,
        &ctx.domtree,
        &ctx.loop_analysis,
        &mut regalloc2::Ctx::default(),
        false,
        &mut control,
    )?;
    Ok(stencil.apply_params(&ctx.func.params))
}

fn compile_in<R>(
    ctx: &mut Context,
    isa: &dyn TargetIsa,
    take: impl FnOnce(&cranelift_codegen::CompiledCode) -> Result<R, String>,
) -> Result<R, String> {
    if vn_jit_image::config::config().print_ir {
        eprintln!("=== CLIF IR ===\n{}", ctx.func.display());
    }
    let _timed = vn_jit_image::timeline::span(vn_jit_image::timeline::Stage::Backend);
    let start = std::time::Instant::now();
    let mut take_opt = Some(take);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let compiled = generate(ctx, isa).map_err(|e| format!("clif compile: {e:?}"))?;
        take_opt.take().unwrap()(&compiled)
    }));
    vn_jit_image::stats::JIT_STATS
        .backend_time_ns
        .fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
    match res {
        Ok(r) => r,
        Err(_) => Err("clif backend compile panicked".to_string()),
    }
}
