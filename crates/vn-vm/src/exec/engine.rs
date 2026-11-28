use crate::exec::driver::FrameDriver;
use vn_jit_image::{Compiled, EpochSource, JitHelpers};
use vn_types::{FunctionProto, VmValue};

pub trait Tiering: Sync {
    fn tiers(&self) -> bool;

    fn eager(&self) -> bool;

    fn compile(
        &self,
        proto: &FunctionProto,
        constants: &[VmValue],
        helpers: JitHelpers,
        epochs: &dyn EpochSource,
        osr: Option<vn_types::ssa::OsrRequest>,
    ) -> Result<Compiled, String>;
}

pub struct NoTiering;

pub static NO_TIERING: NoTiering = NoTiering;

impl Tiering for NoTiering {
    fn tiers(&self) -> bool {
        false
    }

    fn eager(&self) -> bool {
        false
    }

    fn compile(
        &self,
        _proto: &FunctionProto,
        _constants: &[VmValue],
        _helpers: JitHelpers,
        _epochs: &dyn EpochSource,
        _osr: Option<vn_types::ssa::OsrRequest>,
    ) -> Result<Compiled, String> {
        Err("this engine does not tier up".to_owned())
    }
}

pub struct Engine {
    pub driver: &'static dyn FrameDriver,
    pub tiering: &'static dyn Tiering,
}
