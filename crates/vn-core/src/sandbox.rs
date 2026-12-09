pub const CAPABILITY_LABEL: &str = "capability";

crate::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Capability {
        FsRead => "fs.read",
        FsWrite => "fs.write",
        NetClient => "net.client",
        NetServer => "net.server",
        SysEnv => "sys.env",
        SysExec => "sys.exec",
        SysFfi => "sys.ffi",
        Ui => "ui",
    }
}

impl Capability {
    pub const fn bit(self) -> u64 {
        1u64 << (self as u64)
    }

    pub const fn grant_flag(self) -> &'static str {
        match self {
            Self::FsRead => "--allow-read",
            Self::FsWrite => "--allow-write",
            Self::NetClient | Self::NetServer => "--allow-net",
            Self::SysEnv => "--allow-env",
            Self::SysExec => "--allow-all",
            Self::SysFfi => "--allow-ffi",
            Self::Ui => "--allow-ui",
        }
    }

    pub fn grant_flag_for(name: &str) -> &'static str {
        Self::of(name).map_or("--allow-all", |cap| cap.grant_flag())
    }
}
