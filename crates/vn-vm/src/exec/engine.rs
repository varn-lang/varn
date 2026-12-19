use crate::exec::driver::FrameDriver;
use std::rc::Rc;
use vn_jit_image::{Compiled, EpochSource, JitHelpers};
use vn_types::{FunctionProto, PendingCompile, VmValue};

pub enum Tiered {
    Ready(Compiled),
    Pending(Rc<dyn PendingCompile>),
    Failed,
}

pub trait Tiering: Sync {
    fn tiers(&self) -> bool;

    fn eager(&self) -> bool;

    fn compile(
        &self,
        proto: &FunctionProto,
        constants: &[VmValue],
        helpers: JitHelpers,
        epochs: &dyn EpochSource,
        kind: vn_types::mir::CompileKind,
        pending: Option<&dyn PendingCompile>,
    ) -> Tiered;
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
        _kind: vn_types::mir::CompileKind,
        _pending: Option<&dyn PendingCompile>,
    ) -> Tiered {
        Tiered::Failed
    }
}

pub struct Engine {
    pub driver: &'static dyn FrameDriver,
    pub tiering: &'static dyn Tiering,
}
