use std::ffi::c_void;

pub const RUNTIME_FUNCTION_SIZE: usize = 12;
pub const UNWIND_ALIGN: usize = 4;

#[cfg(target_os = "windows")]
mod imp {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RtlAddFunctionTable(
            function_table: *mut c_void,
            entry_count: u32,
            base_address: u64,
        ) -> u8;
        fn RtlDeleteFunctionTable(function_table: *mut c_void) -> u8;
    }

    pub fn add(table: *mut c_void, entries: u32, base: *const u8) -> bool {
        unsafe { RtlAddFunctionTable(table, entries, base as u64) != 0 }
    }

    pub fn delete(table: *mut c_void) {
        unsafe {
            RtlDeleteFunctionTable(table);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub fn add(_table: *mut c_void, _entries: u32, _base: *const u8) -> bool {
        false
    }

    pub fn delete(_table: *mut c_void) {}
}

pub fn add_function_table(table: *mut c_void, entries: u32, base: *const u8) -> bool {
    imp::add(table, entries, base)
}

pub fn delete_function_table(table: *mut c_void) {
    imp::delete(table)
}
