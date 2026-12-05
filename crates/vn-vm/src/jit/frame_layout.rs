use crate::exec::ctx::ExecCtx;
use crate::frame_store::FrameStore;

pub(super) fn probe_vec_words() -> crate::vec_words::VecWords {
    let mut v: Vec<u64> = Vec::with_capacity(7);
    v.extend([0, 0, 0]);
    crate::vec_words::probe(&v)
}

pub(crate) fn probe() -> vn_jit_image::JitFrameLayout {
    let vec_ptr_off = probe_vec_words().ptr_off;

    let stack_off = std::mem::offset_of!(ExecCtx, stack);
    let gpr_ptr_offset = stack_off + std::mem::offset_of!(FrameStore, gpr) + vec_ptr_off;
    let fpr_ptr_offset = stack_off + std::mem::offset_of!(FrameStore, fpr) + vec_ptr_off;
    let refs_ptr_offset = stack_off + std::mem::offset_of!(FrameStore, refs) + vec_ptr_off;
    let dyn_ptr_offset = stack_off + std::mem::offset_of!(FrameStore, dyn_) + vec_ptr_off;

    let allocs_ptr_offset = stack_off + std::mem::offset_of!(FrameStore, allocs) + vec_ptr_off;
    let alloc_size = std::mem::size_of::<crate::frame_store::FrameAlloc>();
    let alloc_bases_offset = std::mem::offset_of!(crate::frame_store::FrameAlloc, bases);
    assert_eq!(
        alloc_bases_offset, 0,
        "FrameAlloc::bases must be the first repr(C) field for the JIT ABI"
    );

    vn_jit_image::JitFrameLayout {
        gpr_ptr_offset,
        fpr_ptr_offset,
        refs_ptr_offset,
        dyn_ptr_offset,
        allocs_ptr_offset,
        alloc_size,
        alloc_bases_offset,
    }
}
