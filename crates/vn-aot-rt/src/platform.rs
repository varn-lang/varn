#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Platform {
    pub arch: String,
    pub os: String,
}

impl Platform {
    pub fn parse(triple: &str) -> Platform {
        let mut parts = triple.split('-');
        let arch = parts.next().unwrap_or_default().to_owned();
        let rest: Vec<&str> = parts.collect();
        let has = |needle: &str| rest.iter().any(|part| part.starts_with(needle));
        let os = if has("windows") {
            "windows"
        } else if has("darwin") || has("macos") {
            "macos"
        } else if has("ios") {
            "ios"
        } else if has("android") {
            "android"
        } else if has("linux") {
            "linux"
        } else if has("wasi") {
            "wasi"
        } else {
            "none"
        };
        Platform {
            arch,
            os: os.to_owned(),
        }
    }

    pub fn host() -> Platform {
        Platform {
            arch: std::env::consts::ARCH.to_owned(),
            os: std::env::consts::OS.to_owned(),
        }
    }

    pub fn is_host(&self) -> bool {
        *self == Platform::host()
    }

    pub fn program_suffix(&self) -> &'static str {
        match self.os.as_str() {
            "windows" => ".exe",
            "wasi" => ".wasm",
            _ => "",
        }
    }

    pub fn label(&self) -> String {
        format!("{}-{}", self.arch, self.os)
    }
}
