use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const CAP_FS_READ: u64 = 1 << 0;
pub const CAP_FS_WRITE: u64 = 1 << 1;
pub const CAP_NET_CLIENT: u64 = 1 << 2;
pub const CAP_NET_SERVER: u64 = 1 << 3;
pub const CAP_SYS_ENV: u64 = 1 << 4;
pub const CAP_SYS_EXEC: u64 = 1 << 5;
pub const CAP_SYS_FFI: u64 = 1 << 6;
pub const CAP_UI: u64 = 1 << 7;
pub const CAP_ALL: u64 = u64::MAX;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySet {
    pub mask: u64,

    pub fs_read_paths: Option<Vec<PathBuf>>,

    pub fs_write_paths: Option<Vec<PathBuf>>,

    pub net_hosts: Option<Vec<String>>,

    pub net_ports: Option<Vec<i64>>,

    pub env_vars: Option<Vec<String>>,
}

impl Default for CapabilitySet {
    fn default() -> Self {
        Self::sandbox()
    }
}

impl CapabilitySet {
    pub const fn allow_all() -> Self {
        Self {
            mask: CAP_ALL,
            fs_read_paths: None,
            fs_write_paths: None,
            net_hosts: None,
            net_ports: None,
            env_vars: None,
        }
    }

    pub const fn sandbox() -> Self {
        Self {
            mask: 0,
            fs_read_paths: None,
            fs_write_paths: None,
            net_hosts: None,
            net_ports: None,
            env_vars: None,
        }
    }

    #[inline(always)]
    pub fn has_mask(&self, flag: u64) -> bool {
        (self.mask & flag) == flag
    }

    pub fn has_capability(&self, cap: vn_core::sandbox::Capability) -> bool {
        use vn_core::sandbox::Capability as Cap;
        match cap {
            Cap::FsRead => self.has_mask(CAP_FS_READ),
            Cap::FsWrite => self.has_mask(CAP_FS_WRITE),
            Cap::NetClient => self.has_mask(CAP_NET_CLIENT),
            Cap::NetServer => self.has_mask(CAP_NET_SERVER),
            Cap::SysEnv => self.has_mask(CAP_SYS_ENV),
            Cap::SysExec => self.has_mask(CAP_SYS_EXEC),
            Cap::SysFfi => self.has_mask(CAP_SYS_FFI),
            Cap::Ui => self.has_mask(CAP_UI),
        }
    }

    pub fn check_fs_read(&self, path: &Path) -> bool {
        if !self.has_mask(CAP_FS_READ) {
            return false;
        }
        let Some(ref allowed_paths) = self.fs_read_paths else {
            return true;
        };
        path_matches_any(path, allowed_paths)
    }

    pub fn check_fs_write(&self, path: &Path) -> bool {
        if !self.has_mask(CAP_FS_WRITE) {
            return false;
        }
        let Some(ref allowed_paths) = self.fs_write_paths else {
            return true;
        };
        path_matches_any(path, allowed_paths)
    }

    pub fn check_net_connect(&self, host: &str) -> bool {
        if !self.has_mask(CAP_NET_CLIENT) {
            return false;
        }
        let Some(ref allowed_hosts) = self.net_hosts else {
            return true;
        };
        allowed_hosts.iter().any(|allowed| {
            allowed == "*"
                || allowed.eq_ignore_ascii_case(host)
                || host.len() > allowed.len()
                    && host.ends_with(allowed.as_str())
                    && host.as_bytes()[host.len() - allowed.len() - 1] == b'.'
                    && allowed.as_bytes()[0] != b'.'
                || allowed.starts_with('.') && host.ends_with(allowed.as_str())
        })
    }

    pub fn check_net_listen(&self, port: i64) -> bool {
        if !self.has_mask(CAP_NET_SERVER) {
            return false;
        }
        let Some(ref allowed_ports) = self.net_ports else {
            return true;
        };
        allowed_ports.contains(&port)
    }

    pub fn check_env(&self, key: &str) -> bool {
        if !self.has_mask(CAP_SYS_ENV) {
            return false;
        }
        let Some(ref allowed_vars) = self.env_vars else {
            return true;
        };
        allowed_vars
            .iter()
            .any(|v| v == "*" || v.eq_ignore_ascii_case(key))
    }

    #[inline(always)]
    pub fn check_ffi(&self) -> bool {
        self.has_mask(CAP_SYS_FFI)
    }

    #[inline(always)]
    pub fn check_exec(&self) -> bool {
        self.has_mask(CAP_SYS_EXEC)
    }
}

pub fn scoped_path(path: &Path) -> Option<PathBuf> {
    let mut existing = std::path::absolute(path).ok()?;
    let mut missing = Vec::new();
    loop {
        if let Ok(canonical) = existing.canonicalize() {
            return Some(
                missing
                    .into_iter()
                    .rev()
                    .fold(canonical, |at, name: std::ffi::OsString| at.join(name)),
            );
        }
        if existing.symlink_metadata().is_ok() {
            return None;
        }
        missing.push(existing.file_name()?.to_owned());
        existing.pop();
    }
}

fn path_matches_any(path: &Path, allowed: &[PathBuf]) -> bool {
    scoped_path(path).is_some_and(|at| allowed.iter().any(|prefix| at.starts_with(prefix)))
}
