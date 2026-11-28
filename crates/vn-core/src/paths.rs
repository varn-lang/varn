use crate::env::process;
use std::env::current_dir;
use std::path::PathBuf;

pub fn vn_home_dir() -> PathBuf {
    let settings = process();
    if let Some(home) = &settings.home {
        return home.clone();
    }
    if let Some(home) = &settings.user_home {
        return home.join(".vn");
    }
    current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".vn")
}

pub fn vn_cache_dir() -> PathBuf {
    if let Some(dir) = &process().cache_dir {
        return dir.clone();
    }
    vn_home_dir().join("cache")
}

pub fn portable_path(path: &str) -> String {
    let path = path
        .strip_prefix(r"\\?\")
        .or_else(|| path.strip_prefix("//?/"))
        .unwrap_or(path);
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

pub fn relative_to_cwd(file: &str) -> String {
    let cleaned = portable_path(file);
    std::env::current_dir()
        .ok()
        .and_then(|cwd| {
            let root = portable_path(&cwd.to_string_lossy());
            cleaned.strip_prefix(&format!("{root}/")).map(str::to_owned)
        })
        .unwrap_or(cleaned)
}
