pub mod cache;
pub mod fetcher;
pub mod installer;
pub mod lockfile;
pub mod origin;
pub mod resolver;

pub use lockfile::PmLockfile;
pub use origin::{parse_dependencies, DepOrigin};

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .user_agent("vn-pm/0.1")
        .build()
        .into()
}
