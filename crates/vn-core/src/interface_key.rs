use std::sync::Arc;

pub fn interface_key(module: &str, name: &str) -> Arc<str> {
    Arc::from(format!("{module}#{name}"))
}

pub fn module_of(key: &str) -> Option<&str> {
    key.rsplit_once('#').map(|(module, _)| module)
}
