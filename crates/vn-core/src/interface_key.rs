use std::sync::Arc;

pub fn interface_key(module: &str, name: &str) -> Arc<str> {
    Arc::from(format!("{module}#{name}"))
}
