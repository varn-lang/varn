use vn_macros::natives;
use vn_types::value::MapRef;
use vn_types::{NativeCtx, VmValue};


fn get_map(ctx: &dyn NativeCtx, this: VmValue) -> Option<MapRef> {
    ctx.as_map(this)
}

natives! {
    class Map {
        constructor(ctx, _this, entries) => {
            let map = ctx.alloc_map(Vec::new());
            let Some(entries) = entries else {
                return map;
            };
            for index in 0..entries.len(ctx) {
                let Some(entry) = entries.get(ctx, index) else {
                    continue;
                };
                let (Some(key), Some(value)) = (ctx.array_get(entry, 0), ctx.array_get(entry, 1)) else {
                    continue;
                };
                ctx.map_set(map, key, value);
            }
            map
        },
        get(ctx, this, key) => {
            get_map(ctx, this)
                .zip(ctx.find_key(key))
                .and_then(|(m, k)| m.read().get(&k).copied())
        },
        set(ctx, this, key, value) => {
            ctx.map_set(this, key, value);
            Ok(())
        },
        has(ctx, this, key) => {
            match (get_map(ctx, this), ctx.find_key(key)) {
                (Some(m), Some(k)) => m.read().contains_key(&k),
                (Some(_) | None, None) | (None, Some(_)) => false,
            }
        },
        delete(ctx, this, key) => {
            match (get_map(ctx, this), ctx.find_key(key)) {
                (Some(m), Some(k)) => m.write().remove(&k).is_some(),
                (Some(_) | None, None) | (None, Some(_)) => false,
            }
        },
        clear(ctx, this) => {
            if let Some(m) = get_map(ctx, this) {
                m.write().clear();
            }
        },
        keys(ctx, this) => {
            match get_map(ctx, this) {
                Some(m) => m.read().keys().map(|k| k.0).collect(),
                None => Vec::new(),
            }
        },
        values(ctx, this) => {
            match get_map(ctx, this) {
                Some(m) => m.read().values().copied().collect(),
                None => Vec::new(),
            }
        },
        entries(ctx, this) => {
            match get_map(ctx, this) {
                Some(m) => {
                    let pairs: Vec<(VmValue, VmValue)> =
                        m.read().iter().map(|(k, v)| (k.0, *v)).collect();
                    pairs
                        .into_iter()
                        .map(|(k, v)| ctx.alloc_tuple(vec![k, v]))
                        .collect()
                }
                None => Vec::new(),
            }
        },
        forEach(ctx, this, callback) => {
            if let Some(m) = get_map(ctx, this) {
                let pairs: Vec<(VmValue, VmValue)> =
                    m.read().iter().map(|(k, v)| (k.0, *v)).collect();
                for (k, v) in pairs {
                    ctx.call_vm(callback, &[v, k, this])?;
                }
            }
            Ok(())
        },
        size(ctx, this) => get_map(ctx, this).map(|m| m.read().len() as i64).unwrap_or(0),
    }
}
