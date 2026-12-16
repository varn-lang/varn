use crate::exec::ExecCtx;
use vn_types::{NativeCtx, VmValue};

pub(crate) fn toml_parse(ctx: &mut ExecCtx, text: &str) -> Result<VmValue, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    Ok(build(ctx, &toml::Value::Table(table)))
}

fn build(ctx: &mut ExecCtx, value: &toml::Value) -> VmValue {
    match value {
        toml::Value::String(text) => ctx.heap.alloc_str_dynamic(text),
        toml::Value::Integer(number) => VmValue::from_int(*number),
        toml::Value::Float(number) => VmValue::from_f64(*number),
        toml::Value::Boolean(flag) => VmValue::from_bool(*flag),
        toml::Value::Datetime(moment) => ctx.heap.alloc_str_dynamic(moment.to_string()),
        toml::Value::Array(items) => {
            let built: Vec<VmValue> = items.iter().map(|item| build(ctx, item)).collect();
            ctx.alloc_array_inferred(built)
        }
        toml::Value::Table(table) => {
            let mut entries = Vec::with_capacity(table.len());
            for (key, item) in table {
                let key = ctx.heap.alloc_str_dynamic(key);
                entries.push((key, build(ctx, item)));
            }
            ctx.alloc_map(entries)
        }
    }
}

pub(crate) fn toml_stringify(ctx: &ExecCtx, value: VmValue) -> Result<String, String> {
    let json = ctx.json_stringify(value)?;
    let parsed: toml::Value =
        serde_json::from_str(&json).map_err(|e| format!("TOML.stringify: {e}"))?;
    match parsed {
        toml::Value::Table(table) => {
            toml::to_string(&table).map_err(|e| format!("TOML.stringify: {e}"))
        }
        toml::Value::String(_)
        | toml::Value::Integer(_)
        | toml::Value::Float(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_)
        | toml::Value::Array(_) => Err("TOML.stringify: the top level must be a table".to_owned()),
    }
}
