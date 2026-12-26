use std::rc::Rc;

use crate::closure::{UpvalueCell, VmClosure};
use crate::exec::ctx::ExecCtx;
use crate::frame::CallFrame;
use crate::heap::HeapObj;
use vn_types::FunctionProto;

const RCBOX_PREFIX: usize = 2 * std::mem::size_of::<usize>();

fn word_at(base: usize, off: usize) -> usize {
    unsafe { *((base + off) as *const usize) }
}

fn upvalue_cell_off() -> usize {
    let captured = HeapObj::Upvalue(UpvalueCell::open(crate::frame_store::SlotAddr {
        class: crate::frame_store::SlotClass::Dyn,
        idx: 0,
    }));
    let HeapObj::Upvalue(cell) = &captured else {
        unreachable!("the probe builds a captured variable")
    };
    std::ptr::from_ref(cell) as usize - std::ptr::from_ref(&captured) as usize
        + vn_types::cell::HEADER_BYTES
}

pub(crate) fn probe() -> vn_jit_image::JitCallLayout {
    let proto = Rc::new(FunctionProto::default());
    let closure = Rc::new(VmClosure::new(
        Rc::clone(&proto),
        Vec::new(),
        crate::settings::ExecSettings::default(),
    ));
    let control = Rc::as_ptr(&closure) as usize - RCBOX_PREFIX;

    let slot: Option<HeapObj> = Some(HeapObj::VmClosure(Rc::clone(&closure)));
    let size = std::mem::size_of::<Option<HeapObj>>();
    let bytes = unsafe { std::slice::from_raw_parts(&slot as *const _ as *const u8, size) };
    let closure_tag = bytes[0] as usize;
    let closure_payload_off = (0..=size - 8)
        .find(|&off| usize::from_ne_bytes(bytes[off..off + 8].try_into().unwrap()) == control)
        .expect("VmClosure payload probe failed")
        + vn_types::cell::HEADER_BYTES;

    let strong = Rc::strong_count(&closure);
    let rc_strong_off = (0..RCBOX_PREFIX)
        .step_by(8)
        .find(|&off| word_at(control, off) == strong)
        .expect("Rc strong count probe failed");
    let extra = Rc::clone(&closure);
    assert_eq!(
        word_at(control, rc_strong_off),
        strong + 1,
        "Rc strong count probe ambiguous"
    );
    drop(extra);

    let closure_proto_off = std::mem::offset_of!(VmClosure, proto);
    assert_eq!(
        word_at(Rc::as_ptr(&closure) as usize, closure_proto_off),
        Rc::as_ptr(&proto) as usize - RCBOX_PREFIX,
        "VmClosure.proto does not hold the proto's Rc control pointer"
    );

    let owned = CallFrame::new_owned(Rc::clone(&closure), CallFrame::NO_ACTIVATION);
    let frame_closure_off = std::mem::offset_of!(CallFrame, closure);
    let frame_class_off = std::mem::offset_of!(CallFrame, current_class);
    let frame_addr = &owned as *const CallFrame as usize;
    assert_eq!(
        word_at(frame_addr, frame_closure_off),
        control,
        "Rc<VmClosure> does not store the control pointer"
    );
    assert_eq!(
        word_at(frame_addr, frame_class_off),
        0,
        "Option<Rc<ClassObj>>::None is not a null word"
    );
    let CallFrame {
        closure: _,
        ip: _,
        base: _,
        current_class: _,
        return_reg: _,
        awaited: _,
    } = &owned;
    drop(owned);
    drop(slot);

    let crate::vec_words::VecWords {
        ptr_off: vec_ptr_off,
        len_off: vec_len_off,
        cap_off: vec_cap_off,
    } = super::frame_layout::probe_vec_words();
    let class =
        vn_types::ClassObj::new_rc(vn_types::value::reserve_class_id(), "", "__probe_vtable");
    let class_addr = Rc::as_ptr(&class) as usize;
    let vtable_vec_off = class.vtable.as_ptr() as usize - class_addr;
    class.vtable.borrow_mut().push(vn_types::VmValue::null());
    assert_eq!(
        word_at(class_addr, vtable_vec_off + vec_ptr_off),
        class.vtable.borrow().as_ptr() as usize,
        "ClassObj vtable data pointer probe failed"
    );
    let frames_off = std::mem::offset_of!(ExecCtx, frames)
        + crate::frame_stack::FrameStack::frames_field_offset();

    vn_jit_image::JitCallLayout {
        closure_tag,
        closure_payload_off,
        rc_value_off: RCBOX_PREFIX,
        rc_strong_off,
        closure_proto_off,
        closure_upvalues_off: std::mem::offset_of!(VmClosure, upvalues) + vec_ptr_off,
        upvalue_value_off: upvalue_cell_off() + std::mem::offset_of!(UpvalueCell, value),
        upvalue_open_off: upvalue_cell_off() + std::mem::offset_of!(UpvalueCell, open),
        proto_function_off: std::mem::offset_of!(FunctionProto, function),
        proto_native_off: std::mem::offset_of!(FunctionProto, jit_native),
        proto_native_sig_off: std::mem::offset_of!(FunctionProto, jit_native_sig),
        proto_epoch_off: std::mem::offset_of!(FunctionProto, jit_epoch),
        frames_ptr_off: frames_off + vec_ptr_off,
        frames_len_off: frames_off + vec_len_off,
        classes_off: std::mem::offset_of!(ExecCtx, jit)
            + std::mem::offset_of!(crate::exec::ctx::JitState, classes),
        self_closure_off: std::mem::offset_of!(ExecCtx, jit)
            + std::mem::offset_of!(crate::exec::ctx::JitState, self_closure),
        self_depth_off: std::mem::offset_of!(ExecCtx, jit)
            + std::mem::offset_of!(crate::exec::ctx::JitState, self_depth),
        frames_cap_off: frames_off + vec_cap_off,
        frame_size: std::mem::size_of::<CallFrame>(),
        frame_closure_off,
        frame_ip_off: std::mem::offset_of!(CallFrame, ip),
        frame_base_off: std::mem::offset_of!(CallFrame, base),
        frame_class_off,
        frame_return_reg_off: std::mem::offset_of!(CallFrame, return_reg),
        frame_awaited_off: std::mem::offset_of!(CallFrame, awaited),
        class_vtable_ptr_off: vtable_vec_off + vec_ptr_off,
        class_vtable_len_off: vtable_vec_off + vec_len_off,
        class_vtable_version_off: std::mem::offset_of!(vn_types::ClassObj, vtable_version),
        no_activation: CallFrame::NO_ACTIVATION,
        no_return_reg: CallFrame::NO_RETURN_REG as usize,
        max_call_depth: crate::frame::MAX_CALL_DEPTH,
    }
}
