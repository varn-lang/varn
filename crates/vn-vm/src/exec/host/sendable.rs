use crate::exec::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_types::NativeCtx;

pub(super) fn to_sendable(
    ctx: &ExecCtx,
    val: VmValue,
) -> Result<vn_types::value::SendValue, String> {
    let plain = plain_sendable(ctx, val)?;
    Ok(match crate::exec::reified::export(&ctx.heap, val) {
        Some((classes, desc)) => vn_types::value::SendValue::Typed {
            classes,
            desc,
            inner: Box::new(plain),
        },
        None => plain,
    })
}

fn plain_sendable(ctx: &ExecCtx, val: VmValue) -> Result<vn_types::value::SendValue, String> {
    if val.is_null() {
        return Ok(vn_types::value::SendValue::Null);
    }
    if val.is_bool() {
        return Ok(vn_types::value::SendValue::Bool(val.as_bool()));
    }
    if val.is_int() {
        return Ok(vn_types::value::SendValue::Int(val.as_int()));
    }
    if val.is_u64() {
        return Ok(vn_types::value::SendValue::U64(val.as_u64()));
    }
    if let Some(c) = val.as_char() {
        return Ok(vn_types::value::SendValue::Char(c));
    }
    if val.is_f32() {
        return Ok(vn_types::value::SendValue::F32(
            (val.as_f64() as f32).to_bits(),
        ));
    }
    if val.is_f64() {
        return Ok(vn_types::value::SendValue::Float(val.as_f64().to_bits()));
    }
    if val.is_sso() {
        let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
        return Ok(vn_types::value::SendValue::Str(
            val.sso_as_str(&mut buf).to_owned(),
        ));
    }
    if val.is_variant()
        && let Some(view) = ctx.heap.enum_view(val)
    {
        let enum_module = view
            .class_id
            .and_then(vn_types::ClassObj::find_by_id)
            .map(|class| class.module.to_string())
            .unwrap_or_default();
        return Ok(vn_types::value::SendValue::EnumVariant(Box::new(
            vn_types::value::SendEnumVariant {
                enum_module,
                enum_name: view.def.enum_name.to_string(),
                variant_name: view.def.variant_name.to_string(),
                variant_tag: view.tag(),
                shared: view.def.shared,
                plain: view.def.plain,
                fields: view.def.fields.iter().map(|f| f.to_string()).collect(),
                slots: Vec::new(),
            },
        )));
    }
    if val.is_heap() {
        if let Some(inst) = ctx.heap.instance_of(val)
            && vn_types::ClassObj::find_by_id(inst.class_id)
                .is_some_and(|cls| crate::task::derives_from_error(&cls))
            && let Some(error) = crate::task::error_value(&ctx.heap, val)
        {
            return Ok(error);
        }
        if let Some(inst) = ctx.heap.instance_of(val)
            && let Some(cls) = vn_types::ClassObj::find_by_id(inst.class_id)
        {
            let layout = cls.layout();
            if let Some(end) = vn_types::value::ChannelEndpoint::of_class(&cls) {
                let id = layout
                    .get_field(vn_types::value::ENDPOINT_ID_FIELD)
                    .and_then(|f| inst.read_field(f))
                    .filter(|v| v.is_int())
                    .map(|v| v.as_int() as u64)
                    .ok_or_else(|| {
                        format!("{}: endpoint without a channel id", end.class_name())
                    })?;
                return Ok(vn_types::value::SendValue::Endpoint(end, id));
            }
            if cls.is_native || !layout.is_value {
                return Err(format!(
                    "an instance of '{}' cannot be sent to another isolate: only structs, enums, records and plain data cross",
                    cls.name
                ));
            }
            let mut fields = Vec::with_capacity(layout.fields.len());
            for f in &layout.fields {
                if let Some(v) = inst.read_field(f) {
                    fields.push((f.name.to_string(), ctx.to_sendable(v)?));
                }
            }
            return Ok(vn_types::value::SendValue::Struct {
                module: cls.module.to_string(),
                name: cls.name.clone(),
                fields,
            });
        }
        match ctx.heap.get(val.as_heap()) {
            Some(HeapObj::Str(s)) => Ok(vn_types::value::SendValue::Str(s.to_string())),
            Some(HeapObj::Array(arr)) => {
                let mut items = Vec::with_capacity(arr.len());
                for i in 0..arr.len() {
                    items.push(ctx.to_sendable(arr.get_vm(i).unwrap())?);
                }
                Ok(vn_types::value::SendValue::Array(items))
            }
            Some(HeapObj::Object(obj)) => {
                let borrow = obj.borrow();

                if borrow
                    .class()
                    .is_some_and(|cls| crate::task::derives_from_error(&cls))
                    && let Some(error) = crate::task::error_value(&ctx.heap, val)
                {
                    return Ok(error);
                }

                let mut map = Vec::new();
                for (k, nv) in borrow.iter() {
                    map.push((k.to_string(), ctx.to_sendable(nv)?));
                }
                Ok(vn_types::value::SendValue::Object(map))
            }
            Some(HeapObj::Map(map_ref)) => {
                let map_ref = *map_ref;
                let mut items = Vec::new();
                for (k, v) in map_ref.read().iter() {
                    items.push((ctx.to_sendable(k.0)?, ctx.to_sendable(*v)?));
                }
                Ok(vn_types::value::SendValue::Map(items))
            }
            Some(HeapObj::Set(set_ref)) => {
                let set_ref = *set_ref;
                let mut items = Vec::new();
                for v in set_ref.read().iter() {
                    items.push(ctx.to_sendable(v.0)?);
                }
                Ok(vn_types::value::SendValue::Set(items))
            }
            Some(HeapObj::BigInt(b)) => Ok(vn_types::value::SendValue::BigInt((**b).clone())),
            Some(HeapObj::Decimal(d)) => Ok(vn_types::value::SendValue::Decimal((**d).clone())),
            Some(HeapObj::EnumVariant(d)) => {
                let d = d.clone();
                let enum_module = d
                    .enum_class_id
                    .and_then(vn_types::ClassObj::find_by_id)
                    .map(|class| class.module.to_string())
                    .unwrap_or_default();
                let slots = d
                    .slots
                    .iter()
                    .map(|s| ctx.to_sendable(*s))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(vn_types::value::SendValue::EnumVariant(Box::new(
                    vn_types::value::SendEnumVariant {
                        enum_module,
                        enum_name: d.def.enum_name.to_string(),
                        variant_name: d.def.variant_name.to_string(),
                        variant_tag: d.tag(),
                        shared: d.def.shared,
                        plain: d.def.plain,
                        fields: d.def.fields.iter().map(|f| f.to_string()).collect(),
                        slots,
                    },
                )))
            }
            Some(HeapObj::Range(r)) => {
                let fields = vec![
                    (
                        vn_core::MemberKey::Start.name().to_string(),
                        vn_types::value::SendValue::Int(r.start),
                    ),
                    (
                        vn_core::MemberKey::End.name().to_string(),
                        vn_types::value::SendValue::Int(r.end),
                    ),
                    (
                        vn_core::MemberKey::Inclusive.name().to_string(),
                        vn_types::value::SendValue::Bool(r.inclusive),
                    ),
                    ("step".to_string(), vn_types::value::SendValue::Int(r.step)),
                ];
                Ok(vn_types::value::SendValue::Object(fields))
            }
            Some(
                HeapObj::Tuple(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => Err("Value cannot be sent to an isolate".to_string()),
        }
    } else {
        Err("Value cannot be sent to an isolate".to_string())
    }
}
