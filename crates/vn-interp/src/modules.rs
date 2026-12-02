use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

#[inline(always)]
pub(crate) fn op_load_module(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    closure: &VmClosure,
    frame_idx: usize,
    dest_reg: usize,
) -> VmResult<()> {
    let spec_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let spec_nv = closure.constants[spec_idx];
    let spec = cx
        .heap
        .str_val(spec_nv)
        .expect("OpLoadModule: not a string constant");

    cx.frames[frame_idx].ip = *ip;
    let module_nv = cx.load_module(&spec)?;
    if cx.vm_suspend.is_some() {
        *ip -= 2;
        cx.frames[frame_idx].ip = *ip;
        return Ok(());
    }
    cx.check_import_layout(module_nv, &spec, &closure.proto)?;
    let base = cx.frames[frame_idx].base;
    cx.stack.unbox_into_reg(base, dest_reg, module_nv)?;
    Ok(())
}

#[inline(always)]
pub(crate) fn op_load_module_slot(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    frame_idx: usize,
    dest_reg: usize,
) -> VmResult<()> {
    let w = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let src_reg = (w >> 8) as usize;
    let slot_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;

    let base = cx.frames[frame_idx].base;
    let module_val = cx.stack.box_reg(base, src_reg);
    if !module_val.is_heap() {
        return Err(vn_vm::error::RuntimeError::new(format!(
            "OpLoadModuleSlot: target is not a module object: {:?}",
            module_val
        )));
    }

    if let Some(vn_vm::heap::HeapObj::Module(m)) = cx.heap.get(module_val.as_heap()) {
        if let Some(val) = m.get_slot(slot_idx) {
            cx.stack.unbox_into_reg(base, dest_reg, val)?;
        } else {
            return Err(vn_vm::error::RuntimeError::new(format!(
                "OpLoadModuleSlot: slot {} out of bounds for module {}",
                slot_idx,
                m.id.as_str()
            )));
        }
    } else {
        return Err(vn_vm::error::RuntimeError::new(format!(
            "OpLoadModuleSlot: target is not a ModuleObj heap object: {:?}",
            module_val
        )));
    }

    Ok(())
}

#[inline(always)]
pub(crate) fn op_store_module_slot(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    frame_idx: usize,
    val_reg: usize,
) -> VmResult<()> {
    let slot_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;

    let base = cx.frames[frame_idx].base;
    let val_nv = cx.stack.box_reg(base, val_reg);

    let exports_nv = if let Some(nv) = cx.modules.exports.get(&frame_idx).copied() {
        nv
    } else {
        return Err(vn_vm::error::RuntimeError::new(
            "OpStoreModuleSlot: no active module object for current frame".to_string(),
        ));
    };

    if !exports_nv.is_heap() {
        return Err(vn_vm::error::RuntimeError::new(
            "OpStoreModuleSlot: active module object is not a heap object".to_string(),
        ));
    }

    if let Some(vn_vm::heap::HeapObj::Module(m)) = cx.heap.get_mut(exports_nv.as_heap()) {
        let m = std::rc::Rc::make_mut(m);
        m.set_slot(slot_idx, val_nv);
        cx.heap.write_barrier(exports_nv.as_heap(), val_nv);
    } else {
        return Err(vn_vm::error::RuntimeError::new(
            "OpStoreModuleSlot: active module object is not a ModuleObj".to_string(),
        ));
    }

    Ok(())
}
