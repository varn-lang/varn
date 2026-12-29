use vn_types::{NativeCallee, VmValue};

pub const JIT_HELPERS_VERSION: u32 = 41;

pub const NATIVE_FRAMELESS: u64 = 1 << 63;

pub const NATIVE_REST: u64 = 1 << 62;

pub const NATIVE_GENERATOR: u64 = 1 << 61;

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitArrayLayout {
    pub state_off: usize,

    pub kind_off: usize,

    pub remembered_state: usize,
    pub state_mask: usize,

    pub vec_ptr_off: usize,

    pub array_tag: usize,
    pub tuple_tag: usize,

    pub str_tag: usize,

    pub payload_off: usize,

    pub repr_off: usize,

    pub disc_off: usize,

    pub elems_ptr_off: usize,
    pub elems_len_off: usize,
    pub elems_cap_off: usize,
    pub elems_owned_bit: usize,
}

pub const UNFRAMED_ARGS: usize = 6;

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitBufferLayout {
    pub payload_off: usize,

    pub buffer_tag: usize,

    pub buf_rc_off: usize,

    pub buf_offset_off: usize,

    pub buf_len_off: usize,

    pub rc_value_off: usize,

    pub vec_ptr_off: usize,

    pub vec_len_off: usize,
}

#[derive(Debug, Clone, Copy, Default, Hash)]
pub struct JitGeneratorLayout {
    pub running_off: usize,
    pub cell_off: usize,
    pub status_off: usize,
    pub suspended: usize,
    pub in_progress: usize,
    pub slots_off: usize,
    pub closure_off: usize,
    pub outer_off: usize,
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct JitInstanceAlloc {
    pub cells_off: usize,
    pub classes_off: usize,

    pub native_off: usize,

    pub class_tag: usize,

    pub class_ref_off: usize,
    pub class_id_off: usize,
    pub class_extended_off: usize,
    pub type_answers_off: usize,

    pub hotspot_off: usize,
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct JitObjectLayout {
    pub object_tag: usize,

    pub payload_off: usize,

    pub payload_len_off: usize,

    pub data_off: usize,

    pub len_off: usize,

    pub values_off: usize,

    pub shape_off: usize,

    pub shape_id_off: usize,
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct JitCallLayout {
    pub closure_tag: usize,

    pub closure_payload_off: usize,

    pub rc_value_off: usize,

    pub rc_strong_off: usize,

    pub closure_proto_off: usize,
    pub closure_upvalues_off: usize,
    pub proto_function_off: usize,
    pub upvalue_value_off: usize,
    pub upvalue_open_off: usize,

    pub proto_native_off: usize,
    pub proto_native_sig_off: usize,
    pub proto_epoch_off: usize,

    pub frames_ptr_off: usize,
    pub frames_len_off: usize,
    pub classes_off: usize,
    pub self_closure_off: usize,
    pub self_depth_off: usize,
    pub frames_cap_off: usize,

    pub frame_size: usize,
    pub frame_closure_off: usize,
    pub frame_ip_off: usize,
    pub frame_base_off: usize,
    pub frame_class_off: usize,
    pub frame_return_reg_off: usize,
    pub frame_awaited_off: usize,

    pub class_vtable_ptr_off: usize,
    pub class_vtable_len_off: usize,
    pub class_vtable_version_off: usize,
    pub no_activation: usize,
    pub no_return_reg: usize,
    pub max_call_depth: usize,
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct JitFrameLayout {
    pub gpr_ptr_offset: usize,
    pub fpr_ptr_offset: usize,
    pub refs_ptr_offset: usize,
    pub dyn_ptr_offset: usize,

    pub allocs_ptr_offset: usize,

    pub alloc_size: usize,

    pub alloc_bases_offset: usize,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitStrLayout {
    pub shared_disc: usize,
    pub shared_arc_off: usize,
    pub shared_ascii_off: usize,
    pub arc_data_off: usize,
    pub inline_disc: usize,
    pub inline_len_off: usize,
    pub inline_ascii_off: usize,
    pub inline_bytes_off: usize,
    pub view_disc: usize,
    pub view_base_off: usize,
    pub view_start_off: usize,
    pub view_len_off: usize,
    pub view_ascii_off: usize,
    pub ascii_yes: usize,
    pub key_off: usize,
    pub key_cells_off: usize,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitHelpers {
    pub add: usize,
    pub alloc_instance: usize,
    pub array_extend: usize,
    pub array_length: usize,
    pub array_push: usize,
    pub assert_not_null: usize,
    pub await_call: usize,
    pub await_slot: usize,
    pub await_interface: usize,
    pub await_helper: usize,
    pub generator_enter: usize,
    pub generator_leave: usize,
    pub generator_settle: usize,
    pub generator_save: usize,
    pub generator_restore: usize,
    pub bind_method: usize,
    pub bind_slot_method: usize,
    pub bind_receiver: usize,
    pub bind_super_slot: usize,
    pub bit_and: usize,
    pub bit_or: usize,
    pub bit_xor: usize,
    pub build_array_window: usize,
    pub build_map_window: usize,
    pub array_index_of: usize,
    pub build_object_window: usize,
    pub build_str: usize,
    pub build_tuple_window: usize,
    pub bytes_length: usize,
    pub class_member_op: usize,
    pub close_upvalue: usize,
    pub convert: usize,
    pub declare_layout: usize,
    pub div: usize,
    pub eq: usize,
    pub freeze_class: usize,
    pub gc_safepoint: usize,
    pub get_enum_name: usize,
    pub get_enum_tag: usize,
    pub get_fixed_field: usize,
    pub get_index: usize,
    pub get_property_flat: usize,
    pub get_property_maybe: usize,
    pub get_super: usize,
    pub gt: usize,
    pub gte: usize,
    pub inherit: usize,
    pub type_test: usize,
    pub type_fits: usize,
    pub intrinsic_window: usize,
    pub math_floor: usize,
    pub math_ceil: usize,
    pub math_round: usize,
    pub math_sin: usize,
    pub math_cos: usize,
    pub math_tan: usize,
    pub math_log: usize,
    pub math_exp: usize,
    pub math_pow: usize,
    pub is_array: usize,
    pub jit_array_get_fast: usize,
    pub jit_array_set_fast: usize,
    pub jit_call_leave: usize,
    pub jit_call_direct_cached: usize,
    pub jit_call_method_cached_window: usize,
    pub jit_call_method_window: usize,
    pub jit_invoke_slot_window: usize,
    pub jit_interface_invoke_window: usize,
    pub interface_get_flat: usize,
    pub interface_set_flat: usize,
    pub jit_super_invoke_slot_window: usize,
    pub jit_call_native_spread_window: usize,
    pub jit_call_native_window: usize,
    pub jit_call_spread_window: usize,
    pub jit_invoke_window: usize,
    pub jit_note_slow_call: usize,
    pub jit_call_unframed: usize,
    pub jit_unwind_self: usize,
    pub jit_push_native_frame: usize,
    pub jit_release_closure: usize,
    pub load_global_by_name: usize,
    pub load_module: usize,
    pub load_module_slot: usize,
    pub load_upvalue: usize,
    pub logical_not: usize,
    pub lt: usize,
    pub lte: usize,
    pub make_class: usize,
    pub make_closure_window: usize,
    pub make_enum_variant_const: usize,
    pub new_variant_window: usize,
    pub modulo: usize,
    pub mul: usize,
    pub negate: usize,
    pub neq: usize,
    pub op_in: usize,
    pub pow: usize,
    pub range: usize,
    pub set_fixed_field: usize,
    pub set_index: usize,
    pub set_property: usize,
    pub set_property_flat: usize,
    pub shl: usize,
    pub shr: usize,
    pub spawn: usize,
    pub stack_overflow: usize,
    pub call_depth_overflow: usize,
    pub stamp_throw: usize,
    pub push_try: usize,
    pub store_global_by_name: usize,
    pub store_module_slot: usize,
    pub store_upvalue: usize,
    pub str_append: usize,
    pub str_ascii_bytes: usize,
    pub str_char_at: usize,
    pub str_char_code_at: usize,
    pub str_concat: usize,
    pub str_ends_with: usize,
    pub str_includes: usize,
    pub map_get: usize,
    pub map_has: usize,
    pub set_has: usize,
    pub map_set: usize,
    pub set_add: usize,
    pub str_index_of: usize,
    pub str_length: usize,
    pub str_own: usize,
    pub str_slice_range: usize,
    pub stamp: usize,
    pub str_split: usize,
    pub str_starts_with: usize,
    pub str_step: usize,
    pub str_substring: usize,
    pub sub: usize,
    pub to_string: usize,
    pub kind_of_val: usize,
    pub kind_test: usize,
    pub ushr: usize,
    pub wrap_spread: usize,
    pub resolve_native_op: fn(u64) -> Option<&'static NativeCallee>,
    pub array_layout: JitArrayLayout,
    pub buffer_layout: JitBufferLayout,
    pub object_layout: JitObjectLayout,
    pub instance_alloc: JitInstanceAlloc,
    pub heap_field_offset: usize,
    pub nursery_opened_offset: usize,
    pub nursery_limit_offset: usize,
    pub jit_native_result_offset: usize,
    pub generator_layout: JitGeneratorLayout,
    pub jit_error_flag_offset: usize,
    pub jit_unframed_args_offset: usize,
    pub jit_leave_at_offset: usize,
    pub jit_suspended_offset: usize,
    pub jit_osr_ip_offset: usize,
    pub jit_site_ip_offset: usize,
    pub jit_exit_offset: usize,
    pub jit_stack_floor_offset: usize,
    pub globals_offset: usize,
    pub globals_store_offset: usize,
    pub closure_globals_offset: usize,
    pub closure_ic_entries_offset: usize,
    pub poly_ic_slot_size: usize,

    pub closure_direct_entries_offset: usize,

    pub direct_ic_stride: usize,
    pub frame_layout: JitFrameLayout,
    pub call_layout: JitCallLayout,
    pub str_layout: JitStrLayout,
    pub call_targets: &'static [usize],
    pub call_target_names: &'static [&'static str],
}

impl JitHelpers {
    pub fn layout_hash(&self) -> u64 {
        let layouts = (
            &self.array_layout,
            &self.buffer_layout,
            &self.object_layout,
            &self.instance_alloc,
            &self.frame_layout,
            &self.call_layout,
            &self.str_layout,
            &self.generator_layout,
        );
        let offsets = [
            self.heap_field_offset,
            self.nursery_opened_offset,
            self.nursery_limit_offset,
            self.jit_native_result_offset,
            self.jit_error_flag_offset,
            self.jit_unframed_args_offset,
            self.jit_leave_at_offset,
            self.jit_suspended_offset,
            self.jit_osr_ip_offset,
            self.jit_site_ip_offset,
            self.jit_exit_offset,
            self.jit_stack_floor_offset,
            self.globals_offset,
            self.globals_store_offset,
            self.closure_globals_offset,
            self.closure_ic_entries_offset,
            self.poly_ic_slot_size,
            self.closure_direct_entries_offset,
            self.direct_ic_stride,
        ];
        let layout = format!(
            "{JIT_HELPERS_VERSION};{};{};{layouts:?};{offsets:?}",
            std::mem::size_of::<JitHelpers>(),
            self.call_targets.len(),
        );
        vn_core::fingerprint::fingerprint(layout.as_bytes())
    }
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitGetIndexArgs {
    pub obj: VmValue,
    pub key: VmValue,
    pub dest: usize,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitSetIndexArgs {
    pub obj: VmValue,
    pub key: VmValue,
    pub val: VmValue,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitSetPropertyArgs {
    pub obj: VmValue,
    pub val: VmValue,
    pub name_idx: usize,
    pub cs_idx: usize,
    pub ip: usize,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct JitInvokeVirtualArgs {
    pub this_val: VmValue,
    pub name_idx: usize,
    pub arg_start: usize,
    pub arg_count: usize,
    pub dest: usize,
    pub ip: usize,
}
