use cranelift_codegen::isa::OwnedTargetIsa;
use vn_types::mir::CompileKind;
use vn_types::{FunctionProto, VmValue};

use super::abi::{build_host_thunk, build_wrapper};
use super::alloc;
use super::debug::ClifDebugSink;
use vn_jit_image::{native_callable, Activation, CodeImage, JitHelpers, UnwindRecord};

fn boxed_slots(proto: &FunctionProto) -> bool {
    use vn_types::register_meta::SlotKind;
    let scalar = |k: &SlotKind| {
        matches!(
            k,
            SlotKind::Int
                | SlotKind::U64
                | SlotKind::Float
                | SlotKind::F32
                | SlotKind::Bool
                | SlotKind::Char
                | SlotKind::Variant
        )
    };
    proto.param_kinds.iter().any(|k| !scalar(k)) || !scalar(&proto.return_kind)
}

pub fn frame_aware_reasons(proto: &FunctionProto) -> Vec<&'static str> {
    let code = &proto.chunk.code;
    let pool = &proto.chunk.constants;
    let mut r = Vec::new();
    if proto.has_this {
        r.push("this");
    }
    if alloc::has_alloc(code, pool).unwrap_or(true) {
        r.push("alloc");
    }
    if boxed_slots(proto) {
        r.push("boxed");
    }
    if proto.upvalue_count > 0 {
        r.push("upvalue");
    }
    if proto.is_generator {
        r.push("generator");
    }
    if proto.is_async {
        r.push("async");
    }
    r
}

pub fn gate_reason(proto: &FunctionProto) -> Option<String> {
    let words = proto.chunk.code.len();
    if words > vn_jit_image::SIZE_GATE_WORDS && !leaf_safe(proto) {
        return Some(format!(
            "too large (>{} words)",
            vn_jit_image::SIZE_GATE_WORDS
        ));
    }
    None
}

fn leaf_safe(proto: &FunctionProto) -> bool {
    if proto.is_generator || proto.is_async {
        return false;
    }
    !alloc::has_alloc(&proto.chunk.code, &proto.chunk.constants).unwrap_or(true)
}

pub fn try_compile(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: &JitHelpers,
    isa: &OwnedTargetIsa,
    kind: CompileKind,
    debug: Option<&mut ClifDebugSink>,
) -> Result<CodeImage, String> {
    if let Some(reason) = gate_reason(proto) {
        if super::trace() {
            eprintln!("CLIF GATE  {:?}: {reason}", proto.name);
        }
        vn_jit_image::stats::JIT_STATS
            .gate_rejected
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        vn_jit_image::stats::record(|| vn_jit_image::stats::CompileRecord {
            name: crate::fn_name(proto),
            words: proto.chunk.code.len(),
            outcome: vn_jit_image::stats::CompileOutcome::Gated(reason.clone()),
            compile_ns: 0,
        });
        return Err("JIT Bailout: function too large".to_owned());
    }
    if proto.chunk.code.len() > vn_jit_image::SIZE_GATE_WORDS && super::trace() {
        eprintln!(
            "CLIF GATE  {:?}: large but leaf-safe, admitted ({} words)",
            proto.name,
            proto.chunk.code.len()
        );
    }

    lower_proto(proto, constants, helpers, isa, kind, debug)
}

pub fn lower_ungated(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: &JitHelpers,
    isa: &OwnedTargetIsa,
    kind: CompileKind,
) -> Result<CodeImage, String> {
    lower_proto(proto, constants, helpers, isa, kind, None)
}

fn lower_proto(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: &JitHelpers,
    isa: &OwnedTargetIsa,
    kind: CompileKind,
    mut debug: Option<&mut ClifDebugSink>,
) -> Result<CodeImage, String> {
    super::reloc::reset_pinned_address();
    super::reloc::bind_helpers(helpers);

    if let Some(why) = proto.mir.unavailable() {
        if super::trace() {
            eprintln!(
                "clif: from_mir unavailable {}: {why}",
                proto.name.as_deref().unwrap_or("<module>")
            );
        }
        return Err(format!("clif: from_mir unavailable: {why}"));
    }
    let Some(mir) = proto.mir.get() else {
        return Err("clif: from_mir unavailable".into());
    };
    let lowered = match super::from_mir::try_lower(
        proto,
        mir,
        constants,
        helpers,
        isa,
        kind,
        Activation::Native,
        debug.as_deref_mut(),
    ) {
        Ok(lowered) => Ok((lowered, Activation::Native)),
        Err(reason) if reason.starts_with(super::from_mir::NEEDS_ACTIVATION) => {
            super::from_mir::try_lower(
                proto,
                mir,
                constants,
                helpers,
                isa,
                kind,
                Activation::Framed,
                debug.as_deref_mut(),
            )
            .map(|lowered| (lowered, Activation::Framed))
        }
        Err(reason) => Err(reason),
    };
    match lowered {
        Ok((lowered, activation)) => {
            if super::trace() {
                let kind_tag = match kind {
                    CompileKind::Call => String::new(),
                    CompileKind::Loops(nest) => format!(" loops@{nest}"),
                    CompileKind::Resume(ip) => format!(" resume@{ip}"),
                };
                eprintln!(
                    "clif: from_mir {}{} ({activation:?}{})",
                    proto.name.as_deref().unwrap_or("<module>"),
                    kind_tag,
                    if lowered.frameless { ", frameless" } else { "" }
                );
            }
            let wrapper =
                build_wrapper(proto, helpers, isa, activation, kind != CompileKind::Call)?;
            let host = (native_callable(proto, activation) && !proto.is_generator)
                .then(|| build_host_thunk(proto, isa))
                .transpose()?;
            let image = assemble_image(lowered, wrapper, host, activation);
            super::debug::capture_code(&mut debug, &image);
            Ok(image)
        }
        Err(reason) => {
            if super::trace() {
                eprintln!(
                    "clif: from_mir bail {}: {reason}",
                    proto.name.as_deref().unwrap_or("<module>")
                );
            }
            Err(reason)
        }
    }
}

fn assemble_image(
    lowered: super::from_mir::Lowered,
    wrapper: super::piece::CompiledPiece,
    host: Option<super::piece::CompiledPiece>,
    activation: Activation,
) -> CodeImage {
    let entry = lowered.piece;
    let entry_unwind = entry.unwind.clone();
    let entry_len = entry.code.len();
    let body_unwind = lowered.self_body.as_ref().and_then(|b| b.unwind.clone());
    let body_len = lowered.self_body.as_ref().map_or(0, |b| b.code.len());
    let wrapper_unwind = wrapper.unwind.clone();
    let wrapper_len = wrapper.code.len();
    let host_unwind = host.as_ref().and_then(|h| h.unwind.clone());
    let host_len = host.as_ref().map_or(0, |h| h.code.len());
    let body_off = (entry.code.len() + 15) & !15;
    let raw_end = lowered
        .self_body
        .as_ref()
        .map_or(entry.code.len(), |body| body_off + body.code.len());
    let wrapper_off = (raw_end + 15) & !15;
    let host_off = (wrapper_off + wrapper.code.len() + 15) & !15;
    let total = host.as_ref().map_or(wrapper_off + wrapper.code.len(), |h| {
        host_off + h.code.len()
    });
    let mut code = vec![0u8; total];
    code[..entry.code.len()].copy_from_slice(&entry.code);
    if let Some(body) = &lowered.self_body {
        code[body_off..body_off + body.code.len()].copy_from_slice(&body.code);
    }
    code[wrapper_off..wrapper_off + wrapper.code.len()].copy_from_slice(&wrapper.code);
    if let Some(h) = &host {
        code[host_off..host_off + h.code.len()].copy_from_slice(&h.code);
    }
    let shift_wrapper = |off: usize| (wrapper_off + off) as u32;
    let shift_body = |off: usize| (body_off + off) as u32;
    let entry_target = if lowered.self_body.is_some() {
        body_off as u32
    } else {
        0
    };
    let mut call_relocs: Vec<(u32, u32)> = entry
        .call_reloc_offsets
        .iter()
        .map(|&r| (r as u32, entry_target))
        .collect();
    let mut abs_relocs = entry.abs_relocs.clone();
    let mut safepoints: Vec<(u32, Box<[u32]>)> = entry
        .safepoints
        .into_iter()
        .map(|s| (s.return_offset, s.slots))
        .collect();
    let mut locations = entry.locations;
    if let Some(body) = lowered.self_body {
        call_relocs.extend(
            body.call_reloc_offsets
                .iter()
                .map(|&r| (shift_body(r), body_off as u32)),
        );
        abs_relocs.extend(
            body.abs_relocs
                .iter()
                .map(|&(off, sym)| (shift_body(off as usize), sym)),
        );
        safepoints.extend(
            body.safepoints
                .into_iter()
                .map(|s| (shift_body(s.return_offset as usize), s.slots)),
        );
        locations.extend(
            body.locations
                .iter()
                .map(|&(off, loc)| (shift_body(off as usize), loc)),
        );
    }
    call_relocs.extend(
        wrapper
            .call_reloc_offsets
            .iter()
            .map(|&r| (shift_wrapper(r), 0)),
    );
    abs_relocs.extend(
        wrapper
            .abs_relocs
            .iter()
            .map(|&(off, sym)| (shift_wrapper(off as usize), sym)),
    );
    safepoints.extend(
        wrapper
            .safepoints
            .into_iter()
            .map(|s| (shift_wrapper(s.return_offset as usize), s.slots)),
    );
    if let Some(h) = &host {
        call_relocs.extend(
            h.call_reloc_offsets
                .iter()
                .map(|&r| ((host_off + r) as u32, 0)),
        );
        abs_relocs.extend(
            h.abs_relocs
                .iter()
                .map(|&(off, sym)| ((host_off + off as usize) as u32, sym)),
        );
        safepoints.extend(h.safepoints.iter().map(|s| {
            (
                (host_off + s.return_offset as usize) as u32,
                s.slots.clone(),
            )
        }));
    }
    let mut unwind = Vec::new();
    let mut record = |at: usize, piece_unwind: Option<&Box<[u8]>>, len: usize| {
        if let Some(info) = piece_unwind {
            unwind.push(UnwindRecord {
                begin: at as u32,
                end: (at + len) as u32,
                info: info.clone(),
            });
        }
    };
    record(0, entry_unwind.as_ref(), entry_len);
    record(body_off, body_unwind.as_ref(), body_len);
    record(wrapper_off, wrapper_unwind.as_ref(), wrapper_len);
    record(host_off, host_unwind.as_ref(), host_len);
    CodeImage {
        unwind,
        code,
        wrapper_off: wrapper_off as u32,
        host_off: host.as_ref().map(|_| host_off as u32),
        call_relocs,
        abs_relocs,
        natives: lowered.natives,
        safepoints,
        locations,
        activation,
        frameless: lowered.frameless,
        pinned: super::reloc::pinned_address(),
    }
}
