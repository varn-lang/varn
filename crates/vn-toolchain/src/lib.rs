use vn_modules::artifact::{Identity, Toolchain};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/identities.rs"));
}

pub const TOOLCHAIN: Toolchain = Toolchain {
    frontend: Identity(generated::FRONTEND),
    runtime: Identity(generated::RUNTIME),
};
