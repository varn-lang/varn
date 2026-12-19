#[derive(Debug, Default, Clone)]
pub struct KindReport {
    pub nregs: usize,
    pub blocks: Vec<(usize, Vec<String>)>,
}

#[derive(Debug, Default, Clone)]
pub struct CodeBytes {
    pub bytes: Vec<u8>,
    pub raw_off: usize,
    pub raw_len: usize,
    pub entry_off: usize,
    pub locations: Vec<(u32, u32)>,
    pub abs_relocs: Vec<(u32, AbsSym)>,
    pub call_relocs: Vec<(u32, u32)>,
}

#[derive(Debug, Default)]
pub struct ClifDebugSink {
    pub kinds: Option<KindReport>,
    pub clif_ir: Option<String>,
    pub code: Option<CodeBytes>,
}

use vn_jit_image::{AbsSym, CodeImage};
use vn_types::mir::MirProto;
use vn_types::ssa::ValueId;

use cranelift_codegen::ir::Function;

pub(super) fn capture_ir(debug: &mut Option<&mut ClifDebugSink>, func: &Function) {
    if let Some(sink) = debug.as_deref_mut() {
        sink.clif_ir = Some(func.display().to_string());
    }
}

pub(super) fn capture_kinds_ssa(debug: &mut Option<&mut ClifDebugSink>, mir: &MirProto) {
    if let Some(sink) = debug.as_deref_mut() {
        let blocks = mir
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, blk)| {
                let mut vals: Vec<String> = blk.params.iter().map(|v| val_class(mir, *v)).collect();
                vals.extend(
                    blk.insts
                        .iter()
                        .filter_map(|inst| inst.def().map(|v| val_class(mir, v))),
                );
                (!vals.is_empty()).then_some((i, vals))
            })
            .collect();
        sink.kinds = Some(KindReport {
            nregs: mir.register_count as usize,
            blocks,
        });
    }
}

fn val_class(mir: &MirProto, v: ValueId) -> String {
    format!("v{v}:{:?}", mir.value_ty(v))
}

pub(super) fn capture_code(debug: &mut Option<&mut ClifDebugSink>, image: &CodeImage) {
    if let Some(sink) = debug.as_deref_mut() {
        let end = image.host_off.map_or(image.code.len(), |off| off as usize);
        sink.code = Some(CodeBytes {
            bytes: image.code[..end].to_vec(),
            raw_off: 0,
            raw_len: image.raw_len(),
            entry_off: image.wrapper_off as usize,
            locations: image.locations.clone(),
            abs_relocs: image.abs_relocs.clone(),
            call_relocs: image.call_relocs.clone(),
        });
    }
}

use super::lower::try_compile;
use cranelift_codegen::isa::OwnedTargetIsa;
use vn_jit_image::JitHelpers;
use vn_types::{FunctionProto, VmValue};

pub struct ClifInspection {
    pub name: String,

    pub route: Result<(), String>,
    pub kinds: Option<KindReport>,
    pub clif_ir: Option<String>,
    pub code: Option<CodeBytes>,
    pub frame_aware: bool,

    pub framed: bool,

    pub fa_reasons: Vec<&'static str>,
}

pub fn inspect(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: &JitHelpers,
    isa: &OwnedTargetIsa,
) -> ClifInspection {
    let mut sink = ClifDebugSink::default();
    let result = try_compile(
        proto,
        constants,
        helpers,
        isa,
        vn_types::mir::CompileKind::Call,
        Some(&mut sink),
    );
    let (route, frame_aware, framed) = match &result {
        Ok(image) => (
            Ok(()),
            !image.frameless(),
            image.activation() == vn_jit_image::Activation::Framed,
        ),
        Err(e) => (Err(e.clone()), false, false),
    };
    ClifInspection {
        name: proto.name.as_deref().unwrap_or("<top-level>").to_string(),
        route,
        kinds: sink.kinds,
        clif_ir: sink.clif_ir,
        code: sink.code,
        frame_aware,
        framed,
        fa_reasons: super::lower::frame_aware_reasons(proto),
    }
}
