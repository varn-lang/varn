use crate::exec::ctx;
use vn_macros::jit_helper_table;

macro_rules! fill_tail {
    ( $( $field:ident : $path:path ),* $(,)? ) => {{
        let array_layout = crate::heap::Heap::jit_array_layout();
        vn_jit_image::JitHelpers {
            $( $field: $path as *const () as usize, )*
        resolve_native_op: crate::exec::contract::native_op,
            array_layout,
            buffer_layout: crate::heap::Heap::jit_buffer_layout(),
            object_layout: crate::heap::Heap::jit_object_layout(),
            instance_alloc: crate::heap::Heap::jit_instance_alloc(),
            heap_field_offset: std::mem::offset_of!(ctx::ExecCtx, heap),
            nursery_opened_offset: crate::heap::Heap::NURSERY_OPENED_OFFSET,
            nursery_limit_offset: crate::heap::Heap::NURSERY_LIMIT_OFFSET,
            jit_native_result_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, native_result),
            generator_layout: crate::generator::GenState::jit_layout(),
            jit_unframed_args_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, unframed_args),
            jit_error_flag_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, error_flag),
            jit_osr_ip_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, osr_ip),
            jit_leave_at_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, leave_at),
            jit_suspended_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, suspended),
            jit_site_ip_offset: std::mem::offset_of!(ctx::ExecCtx, frames)
                + crate::frame_stack::FrameStack::pending_field_offset(),
            jit_exit_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, exit),
            jit_stack_floor_offset: std::mem::offset_of!(ctx::ExecCtx, jit)
                + std::mem::offset_of!(ctx::JitState, stack_floor),
            globals_offset: std::mem::offset_of!(ctx::ExecCtx, globals),
            globals_store_offset: 2 * std::mem::size_of::<usize>()
                + std::mem::offset_of!(crate::globals::GlobalStore, values)
                + array_layout.vec_ptr_off,
            closure_globals_offset: std::mem::offset_of!(crate::closure::VmClosure, globals)
                + std::mem::offset_of!(crate::globals::ModuleGlobals, slots),
            closure_ic_entries_offset: std::mem::offset_of!(
                crate::closure::VmClosure,
                ic_entries
            ),
            poly_ic_slot_size: vn_types::chunk::POLY_IC_SLOT_SIZE,
            closure_direct_entries_offset: std::mem::offset_of!(
                crate::closure::VmClosure,
                direct_entries
            ),
            direct_ic_stride: vn_types::chunk::DIRECT_CALL_SLOT_SIZE,
            frame_layout: super::frame_layout::probe(),
            call_layout: super::call_layout::probe(),
            str_layout: crate::heap::Heap::jit_str_layout(),
            call_targets: Box::leak(Box::new([ $( $path as *const () as usize, )* ])),
            call_target_names: &[ $( stringify!($field), )* ],
        }
    }};
}

pub fn build_jit_helpers(settings: &crate::settings::ExecSettings) -> vn_jit_image::JitHelpers {
    static HELPERS: std::sync::OnceLock<vn_jit_image::JitHelpers> = std::sync::OnceLock::new();
    let helpers = *HELPERS.get_or_init(|| jit_helper_table!(fill, "src/exec/jit_helpers"));
    let _ = settings;
    helpers
}
