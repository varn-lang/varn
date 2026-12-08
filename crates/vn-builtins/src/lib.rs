pub mod native_ids;
pub mod registry;

pub use registry::{is_known, spec_for, MODULE_REGISTRY};
pub use vn_modules::spec::ModuleSpec;

use vn_modules::library::NativeCatalog;

pub fn natives() -> NativeCatalog {
    NativeCatalog {
        specs: MODULE_REGISTRY,
        op_id: native_ids::native_op_id,
        op_module: native_ids::native_op_module,
    }
}
