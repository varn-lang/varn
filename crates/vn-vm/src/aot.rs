use crate::exec::calls::resolve_constants;
use crate::heap::Heap;
use crate::settings::ExecSettings;
use vn_jit_image::JitHelpers;
use vn_types::{FunctionProto, VmValue};

pub struct LoweringEnv {
    heap: Heap,
    settings: ExecSettings,
}

impl LoweringEnv {
    pub fn new() -> Self {
        let settings = ExecSettings::of(vn_core::env::process(), false);
        Self {
            heap: Heap::new(&settings),
            settings,
        }
    }

    pub fn constants(&mut self, proto: &FunctionProto) -> Vec<VmValue> {
        resolve_constants(proto, &mut self.heap)
    }

    pub fn helpers(&self) -> JitHelpers {
        crate::jit::table_build::build_jit_helpers(&self.settings)
    }
}

pub fn helper_layout_hash() -> u64 {
    let settings = ExecSettings::of(vn_core::env::process(), false);
    crate::jit::table_build::build_jit_helpers(&settings).layout_hash()
}

impl Default for LoweringEnv {
    fn default() -> Self {
        Self::new()
    }
}
