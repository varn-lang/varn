use cranelift_codegen::ir::{ExternalName, Function};
use cranelift_codegen::isa::OwnedTargetIsa;

pub(super) struct CompiledPiece {
    pub code: Vec<u8>,
    pub safepoints: Vec<vn_jit_image::stack_roots::SafepointMap>,

    pub call_reloc_offsets: Vec<usize>,

    pub abs_relocs: Vec<(u32, vn_jit_image::AbsSym)>,

    pub locations: Vec<(u32, u32)>,

    pub unwind: Option<Box<[u8]>>,
}

fn windows_unwind_bytes(
    compiled: &cranelift_codegen::CompiledCode,
    isa: &OwnedTargetIsa,
) -> Result<Option<Box<[u8]>>, String> {
    use cranelift_codegen::isa::unwind::{UnwindInfo, UnwindInfoKind};
    use target_lexicon::{Architecture, OperatingSystem};
    let triple = isa.triple();
    if triple.operating_system != OperatingSystem::Windows
        || triple.architecture != Architecture::X86_64
    {
        return Ok(None);
    }
    let info = compiled
        .create_unwind_info_of_kind(isa.as_ref(), UnwindInfoKind::Windows)
        .map_err(|e| format!("clif: unwind info: {e}"))?;
    let Some(UnwindInfo::WindowsX64(info)) = info else {
        return Ok(None);
    };
    let mut bytes = vec![0u8; info.emit_size()];
    info.emit(&mut bytes);
    Ok(Some(bytes.into_boxed_slice()))
}

fn call_reloc_shape(
    isa: &OwnedTargetIsa,
) -> Result<(cranelift_codegen::binemit::Reloc, i64), String> {
    use cranelift_codegen::binemit::Reloc;
    let architecture = isa.triple().architecture;
    if architecture == target_lexicon::Architecture::X86_64 {
        Ok((Reloc::X86CallPCRel4, -4))
    } else if matches!(architecture, target_lexicon::Architecture::Aarch64(_)) {
        Ok((Reloc::Arm64Call, 0))
    } else {
        Err(format!("clif: no call relocation for {architecture}"))
    }
}

pub(super) fn compile_piece(func: Function, isa: &OwnedTargetIsa) -> Result<CompiledPiece, String> {
    let names = func.params.user_named_funcs().clone();
    let (call_kind, call_addend) = call_reloc_shape(isa)?;
    super::with_ctx(func, isa.as_ref(), |compiled| {
        let mut call_reloc_offsets = Vec::new();
        let mut abs_relocs = Vec::new();
        for reloc in compiled.buffer.relocs() {
            match &reloc.target {
                cranelift_codegen::RelocTarget::ExternalName(ExternalName::User(r)) => {
                    if let Some(sym) = super::reloc::sym_from_name(&names[*r]) {
                        if reloc.kind != cranelift_codegen::binemit::Reloc::Abs8
                            || reloc.addend != 0
                        {
                            return Err(format!(
                                "clif: unexpected absolute reloc {:?}+{}",
                                reloc.kind, reloc.addend
                            ));
                        }
                        abs_relocs.push((reloc.offset, sym));
                        continue;
                    }
                    if reloc.kind != call_kind || reloc.addend != call_addend {
                        return Err(format!(
                            "clif: unexpected call reloc {:?}+{}",
                            reloc.kind, reloc.addend
                        ));
                    }
                    call_reloc_offsets.push(reloc.offset as usize);
                }
                other @ cranelift_codegen::RelocTarget::ExternalName(_)
                | other @ cranelift_codegen::RelocTarget::Label(_) => {
                    return Err(format!("clif: unsupported reloc target {other:?}"))
                }
            }
        }
        let mut safepoints = Vec::new();
        for (return_offset, _span, map) in compiled.buffer.user_stack_maps() {
            let mut slots = Vec::new();
            for (ty, offset) in map.entries() {
                if ty != cranelift_codegen::ir::types::I128 {
                    return Err(format!("clif: stack map slot of type {ty}"));
                }
                slots.push(offset);
            }
            safepoints.push(vn_jit_image::stack_roots::SafepointMap {
                return_offset: *return_offset,
                slots: slots.into_boxed_slice(),
            });
        }
        let locations = compiled
            .buffer
            .get_srclocs_sorted()
            .iter()
            .map(|site| (site.start, site.loc.as_abs()))
            .filter(|(_, loc)| !loc.is_default())
            .map(|(start, loc)| (start, loc.bits()))
            .collect();
        let unwind = windows_unwind_bytes(compiled, isa)?;
        Ok(CompiledPiece {
            unwind,
            code: compiled.code_buffer().to_vec(),
            safepoints,
            call_reloc_offsets,
            abs_relocs,
            locations,
        })
    })
}
