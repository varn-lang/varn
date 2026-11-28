use vn_vm::{Engine, NO_TIERING};

pub static JIT: Engine = Engine {
    driver: &vn_interp::OPCODE_DRIVER,
    tiering: &vn_tier::JIT_TIERING,
};

pub static INTERPRETED: Engine = Engine {
    driver: &vn_interp::OPCODE_DRIVER,
    tiering: &NO_TIERING,
};

pub fn engine_for(no_jit: bool) -> &'static Engine {
    if no_jit {
        &INTERPRETED
    } else {
        &JIT
    }
}

pub fn process_engine() -> &'static Engine {
    engine_for(vn_core::env::process().no_jit)
}
