#![allow(refining_impl_trait)]
pub mod native_ids;
pub mod provider_impl;
pub mod registry;
#[cfg(feature = "runtime")]
pub mod runtime;

pub use provider_impl::{register_provider, register_std, std_load_error, StdInput};

pub use registry::{is_known, spec_for, MODULE_REGISTRY};
pub use vn_modules::spec::ModuleSpec;

#[cfg(feature = "runtime")]
pub mod dispatch;
#[cfg(feature = "runtime")]
pub mod modules;

#[cfg(feature = "runtime")]
pub use dispatch::{BuiltinNatives, NativeGroup, Registry, NATIVES};
#[cfg(feature = "runtime")]
pub use modules::testing::reset_testing_counters;
#[cfg(feature = "runtime")]
pub use vn_types::ResourceStore;
