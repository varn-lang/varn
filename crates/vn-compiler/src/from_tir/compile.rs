use std::sync::Arc;
use std::time::Duration;

use vn_tir::{TirFunction, TirModule};
use vn_types::chunk::{FunctionProto, LocalDebug, LocalPlace};

use crate::passes::Homes;
use crate::ssa::emit::{emit_function_meta, slot_kind_of, FnMeta};
use crate::OptError;

use super::build::{build_function, build_top_level};
use super::function_values::FunctionValues;
use crate::ssa::ir::SsaVar;

type Result<T> = std::result::Result<T, OptError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileMode {
    Optimized,
    Debuggable,
}

pub(crate) struct ModuleScope<'m> {
    pub tir: &'m TirModule,
    pub values: FunctionValues,
    pub unit_variants: Arc<rustc_hash::FxHashMap<u32, i64>>,
    pub lines: &'m [u32],
    pub mode: CompileMode,
}

pub fn line_starts_of(source: &str) -> Vec<u32> {
    let mut starts = vec![0u32];
    for (i, b) in source.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i as u32 + 1);
        }
    }
    starts
}

pub(crate) fn compile_closure(
    scope: &ModuleScope,
    idx: u32,
    source_file: Arc<str>,
) -> Result<FunctionProto> {
    let tir = scope.tir;
    let f = tir
        .functions
        .get(idx as usize)
        .ok_or(OptError::Unsupported(
            "from_tir: closure index out of range",
        ))?;
    compile_one(scope, f, false, source_file, &[], Some(vn_tir::FnId(idx)))
}

fn fn_meta(f: &TirFunction, types: &vn_tir::TyTable) -> FnMeta {
    let defaulted = super::build::defaulted_param_mask(&f.body, f.params.len());
    FnMeta {
        name: f.name.clone(),
        start_line: 1,
        nparams: f.params.len(),
        param_kinds: f
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if defaulted[i] {
                    vn_types::register_meta::SlotKind::Dynamic
                } else {
                    slot_kind_of(*p, |id| types.is_plain_enum(id))
                }
            })
            .collect(),
        return_kind: if f.is_generator {
            vn_types::register_meta::SlotKind::Dynamic
        } else {
            slot_kind_of(f.body_return_ty(types), |id| types.is_plain_enum(id))
        },
        rest: rest_storage(f, types),
        type_args: f.type_args_param.is_some(),
        is_async: f.is_async,
        is_generator: f.is_generator,
        has_this: f.has_this,
        upvalue_count: 0,
    }
}

fn rest_storage(f: &TirFunction, types: &vn_tir::TyTable) -> Option<vn_core::ArrayStorage> {
    use vn_types::mir::{MirTy, RefShape};
    let declared = f.params.last().filter(|_| f.has_rest)?;
    let ty = crate::mir::mir_ty(*declared, types, |id| types.is_plain_enum(id));
    match ty {
        MirTy::Ref {
            shape: RefShape::Array(held),
            ..
        } => Some(held.storage),
        MirTy::Ref { .. }
        | MirTy::Int(_)
        | MirTy::Float(_)
        | MirTy::Bool
        | MirTy::Char
        | MirTy::Variant
        | MirTy::Text { .. }
        | MirTy::Optional(_)
        | MirTy::Boxed
        | MirTy::View(_) => Some(vn_core::ArrayStorage::Boxed),
    }
}

fn local_debug(f: &TirFunction, lines: &[u32]) -> Result<Vec<LocalDebug>> {
    let line_of = |offset: u32| lines.partition_point(|&start| start <= offset) as u32;
    let this = f.has_this.then(|| {
        Ok(LocalDebug {
            name: Arc::from(vn_core::TokenKind::This.as_str()),
            place: LocalPlace::Register(0),
            after_line: 0,
            through_line: u32::MAX,
        })
    });
    let declared = f
        .bindings
        .iter()
        .filter(|binding| !binding.name.starts_with('<'))
        .map(|binding| {
            let register = |var| {
                crate::ssa::emit::debug_register(var, f.params.len()).map(LocalPlace::Register)
            };
            let place = match binding.slot {
                vn_tir::TirSlot::Param(i) => register(SsaVar::Param(i))?,
                vn_tir::TirSlot::Local(i) => register(SsaVar::Local(i))?,
                vn_tir::TirSlot::Capture(i) => LocalPlace::Capture(i as u16),
            };
            Ok(LocalDebug {
                name: binding.name.clone(),
                place,
                after_line: match binding.slot {
                    vn_tir::TirSlot::Param(_) | vn_tir::TirSlot::Capture(_) => 0,
                    vn_tir::TirSlot::Local(_) if binding.visible.start == 0 => 0,
                    vn_tir::TirSlot::Local(_) => line_of(binding.visible.start),
                },
                through_line: if binding.visible.end == u32::MAX {
                    u32::MAX
                } else {
                    line_of(binding.visible.end)
                },
            })
        });
    this.into_iter().chain(declared).collect()
}

fn compile_one(
    scope: &ModuleScope,
    f: &TirFunction,
    is_top_level: bool,
    source_file: Arc<str>,
    export_slots: &[Arc<str>],
    self_fn: Option<vn_tir::FnId>,
) -> Result<FunctionProto> {
    let tir = scope.tir;
    let mut ssa = if is_top_level {
        build_top_level(scope, export_slots)?
    } else {
        build_function(scope, f, self_fn)?
    };
    crate::ssa::verify::recompute_preds(&mut ssa);
    let homes = match scope.mode {
        CompileMode::Optimized => {
            crate::passes::dce::drop_unread_recoveries(&mut ssa);
            Homes::OnlyShared
        }
        CompileMode::Debuggable => Homes::Observed,
    };
    crate::passes::optimize(&mut ssa, homes)?;
    crate::passes::present_values::run(&mut ssa, &scope.tir.types);
    if scope.mode == CompileMode::Optimized {
        crate::passes::text_accumulators::run(&mut ssa);
    }
    let state_size = crate::passes::generator::run(&mut ssa)?;
    crate::passes::await_split::run(&mut ssa)?;
    crate::ssa::verify::recompute_preds(&mut ssa);
    if let Err(why) = crate::ssa::verify::verify(&ssa) {
        return Err(crate::OptError::Internal(format!(
            "from_tir: ssa verify failed for {}: {}",
            f.name, why
        )));
    }
    let mut proto = emit_function_meta(ssa, &fn_meta(f, &scope.tir.types), source_file, scope)?;
    proto.state_size = state_size;
    if let Some(id) = self_fn {
        proto.function = i32::try_from(id.0)
            .map_err(|_| OptError::Unsupported("from_tir: a module has too many functions"))?;
    }
    if scope.mode == CompileMode::Debuggable {
        proto.locals = local_debug(f, scope.lines)?;
    }
    if !is_top_level {
        proto.param_contract = super::describe::param_contract(tir, f)?;
        proto.checks_params = proto.param_contract.is_some();
    }
    if is_top_level {
        proto.global_count = tir.global_names.len() as u32;
        if scope.mode == CompileMode::Debuggable {
            proto.debug_globals = tir.global_names.clone();
        }
    }
    Ok(proto)
}

pub fn compile_module(
    tir: &TirModule,
    export_names: Vec<Arc<str>>,
    source: &str,
    mode: CompileMode,
    measure: bool,
) -> (std::result::Result<FunctionProto, OptError>, Duration) {
    if let Err(errors) = vn_tir::verify_module(tir) {
        return (
            Err(crate::OptError::InvalidTir(
                errors
                    .iter()
                    .map(|e| {
                        format!(
                            "{}:{}..{}: {}",
                            tir.source_file, e.span.start, e.span.end, e.message
                        )
                    })
                    .collect(),
            )),
            Duration::ZERO,
        );
    }
    let lines = line_starts_of(source);
    let scope = ModuleScope {
        tir,
        values: FunctionValues::of(tir),
        unit_variants: Arc::new(vn_tir::globals::unit_variants(tir)),
        lines: &lines,
        mode,
    };
    let source_file = tir.source_file.clone();
    let mut proto = match compile_one(
        &scope,
        &tir.top_level,
        true,
        source_file,
        &export_names,
        None,
    ) {
        Ok(p) => p,
        Err(e) => return (Err(e), Duration::ZERO),
    };
    proto.import_layouts = tir
        .imports
        .iter()
        .filter(|import| !import.is_type_only)
        .map(|import| vn_types::chunk::ImportLayout {
            source: import.source.clone(),
            slots: import
                .specs
                .iter()
                .filter_map(|spec| {
                    let name: Arc<str> = match &spec.kind {
                        vn_tir::TirImportKind::Namespace => return None,
                        vn_tir::TirImportKind::Named(name) => name.clone(),
                    };
                    Some((name, spec.slot?))
                })
                .collect(),
        })
        .filter(|layout| !layout.slots.is_empty())
        .collect();
    proto.export_names = export_names
        .into_iter()
        .map(|s| Arc::from(s.as_ref()))
        .collect();

    let opt_time = match mode {
        CompileMode::Optimized => crate::regalloc::run_post_passes(&mut proto, measure),
        CompileMode::Debuggable => Duration::ZERO,
    };
    if let Err(why) = verify_module_protos(&proto) {
        return (Err(why), Duration::ZERO);
    }
    (Ok(proto), opt_time)
}

fn verify_module_protos(top: &FunctionProto) -> std::result::Result<(), OptError> {
    use vn_types::bytecode::verify_chunk;
    // Identity is by address; traversal is recursive so every use goes
    // through a live borrow instead of a raw pointer.
    fn visit(
        proto: &FunctionProto,
        seen: &mut rustc_hash::FxHashSet<usize>,
    ) -> std::result::Result<(), OptError> {
        if !seen.insert(proto as *const FunctionProto as usize) {
            return Ok(());
        }
        verify_chunk(
            &proto.chunk.code,
            &proto.chunk.constants,
            proto.register_count as u32,
        )
        .map_err(|err| {
            OptError::Internal(format!(
                "from_tir: chunk verify failed for {}: {err}",
                proto.name.as_deref().unwrap_or("<anonymous>"),
            ))
        })?;
        for entry in &proto.chunk.constants {
            if let vn_types::chunk::PoolEntry::Function(rc) = entry {
                visit(rc, seen)?;
            }
        }
        Ok(())
    }
    visit(top, &mut rustc_hash::FxHashSet::default())
}
