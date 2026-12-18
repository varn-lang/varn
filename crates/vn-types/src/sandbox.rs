use crate::NativeError;

pub trait Sandbox {
    fn capabilities(&self) -> &crate::capabilities::CapabilitySet {
        static DEFAULT_CAPS: crate::capabilities::CapabilitySet =
            crate::capabilities::CapabilitySet::sandbox();
        &DEFAULT_CAPS
    }

    fn print_silent(&self) -> bool {
        false
    }

    fn has_capability(&self, cap: vn_core::sandbox::Capability) -> bool {
        self.capabilities().has_capability(cap)
    }

    fn check_fs_read(&self, path: &str) -> bool {
        self.capabilities()
            .check_fs_read(std::path::Path::new(path))
    }

    fn check_fs_write(&self, path: &str) -> bool {
        self.capabilities()
            .check_fs_write(std::path::Path::new(path))
    }

    fn check_net_connect(&self, host: &str) -> bool {
        self.capabilities().check_net_connect(host)
    }

    fn check_net_listen(&self, port: i64) -> bool {
        self.capabilities().check_net_listen(port)
    }

    fn check_env(&self, key: &str) -> bool {
        self.capabilities().check_env(key)
    }

    fn check_ffi(&self) -> bool {
        self.capabilities().check_ffi()
    }

    fn fs_root(&self) -> Option<&std::path::Path> {
        None
    }

    fn resolve_fs_path(&self, path: &str) -> std::path::PathBuf {
        use std::path::Component;
        let rel = std::path::Path::new(path);
        let is_plain_relative = matches!(
            rel.components().next(),
            Some(Component::CurDir) | Some(Component::ParentDir) | Some(Component::Normal(_))
        );
        match self.fs_root() {
            Some(root) if is_plain_relative => root.join(rel),
            _ => rel.to_path_buf(),
        }
    }

    fn check_fs_read_path(&self, path: &std::path::Path) -> bool {
        self.capabilities().check_fs_read(path)
    }

    fn check_fs_write_path(&self, path: &std::path::Path) -> bool {
        self.capabilities().check_fs_write(path)
    }

    fn check_exec(&self) -> bool {
        self.capabilities().check_exec()
    }

    fn require_fs_read(&self, path: &std::path::Path) -> Result<(), NativeError> {
        if self.check_fs_read_path(path) {
            Ok(())
        } else {
            Err(NativeError::capability(
                vn_core::sandbox::Capability::FsRead.name(),
                path.to_string_lossy(),
            ))
        }
    }

    fn require_fs_write(&self, path: &std::path::Path) -> Result<(), NativeError> {
        if self.check_fs_write_path(path) {
            Ok(())
        } else {
            Err(NativeError::capability(
                vn_core::sandbox::Capability::FsWrite.name(),
                path.to_string_lossy(),
            ))
        }
    }
}
