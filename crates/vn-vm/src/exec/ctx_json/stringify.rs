use vn_core::text_repr::write_quoted_str;

use super::*;
use crate::wire_number::{write_finite_float, write_int};

pub(super) fn value_estimate_capacity(ctx: &ExecCtx, val: VmValue) -> usize {
    if ctx.is_array(val) {
        ctx.array_len(val) * 80
    } else if val.is_heap() {
        if let Some(HeapObj::Object(o)) = ctx.heap.get(val.as_heap()) {
            o.borrow().len() * 48 + 32
        } else if let Some(HeapObj::Map(m)) = ctx.heap.get(val.as_heap()) {
            m.read().len() * 48 + 32
        } else {
            128
        }
    } else {
        64
    }
}

thread_local! {
    static FAULT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

pub(super) fn take_fault() -> Option<&'static str> {
    FAULT.with(|fault| fault.take())
}

fn raise(message: &'static str) {
    FAULT.with(|fault| {
        if fault.get().is_none() {
            fault.set(Some(message));
        }
    });
}

fn write_json_float(f: f64, out: &mut String) {
    if f.is_finite() {
        write_finite_float(f, out);
    } else {
        raise("NaN and Infinity have no JSON form");
        out.push_str("null");
    }
}

pub(super) fn write_json_vm(ctx: &ExecCtx, val: VmValue, out: &mut String, depth: usize) {
    if val.is_null() {
        out.push_str("null");
        return;
    }
    if val.is_bool() {
        out.push_str(if val.as_bool() { "true" } else { "false" });
        return;
    }
    if val.is_int() {
        write_int(val.as_int(), out);
        return;
    }
    if val.is_u64() {
        out.push_str(&val.as_u64().to_string());
        return;
    }
    if val.is_f32() {
        let f = val.as_f64() as f32;
        if f.is_finite() {
            crate::wire_number::write_finite_f32(f, out);
        } else {
            raise("NaN and Infinity have no JSON form");
            out.push_str("null");
        }
        return;
    }
    if val.is_f64() {
        let f = val.as_f64();
        write_json_float(f, out);
        return;
    }
    if val.is_variant() {
        write_variant(ctx, val, out);
        return;
    }
    if let Some(c) = val.as_char() {
        write_quoted_str(c.encode_utf8(&mut [0u8; 4]), out);
        return;
    }
    if val.is_sso() {
        let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
        write_quoted_str(val.sso_as_str(&mut buf), out);
        return;
    }
    if val.is_heap() {
        let held = ctx.heap.get(val.as_heap());
        let nests = !matches!(
            held,
            Some(
                HeapObj::Str(_)
                    | HeapObj::BigInt(_)
                    | HeapObj::Decimal(_)
                    | HeapObj::EnumVariant(_)
            )
        );
        if nests && depth >= MAX_NESTING {
            raise("nesting is deeper than 128 levels or the value contains a cycle");
            out.push_str("null");
            return;
        }
        match held {
            Some(HeapObj::Str(text)) => {
                write_quoted_str(text.as_str(), out);
                return;
            }
            Some(HeapObj::Array(a) | HeapObj::Tuple(a)) => {
                out.push('[');
                for i in 0..a.len() {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(elem) = a.get_vm(i) {
                        write_json_vm(ctx, elem, out, depth + 1);
                    }
                }
                out.push(']');
                return;
            }
            Some(HeapObj::Object(o)) => {
                let obj = o.borrow();
                out.push('{');
                let shape = obj.shape();
                let prefixes = shape.json_prefixes();
                let inline = obj.inline_slice();
                for (position, prefix) in prefixes.iter().enumerate() {
                    let slot = shape.slot_at(position);
                    let value = match inline.get(slot) {
                        Some(cell) => cell.get(),
                        None => obj.field_at(slot).unwrap_or_else(VmValue::null),
                    };
                    out.push_str(prefix);
                    write_json_vm(ctx, value, out, depth + 1);
                }
                out.push('}');
                return;
            }
            Some(HeapObj::Map(m)) => {
                let map = m.read();
                out.push('{');
                let mut first = true;
                for (k, &v) in map.iter() {
                    if !first {
                        out.push(',');
                    }
                    first = false;
                    let key_s = ctx.heap.str_repr(k.0);
                    write_quoted_str(&key_s, out);
                    out.push(':');
                    write_json_vm(ctx, v, out, depth + 1);
                }
                out.push('}');
                return;
            }
            Some(HeapObj::BigInt(b)) => {
                out.push_str(&b.to_string());
                return;
            }
            Some(HeapObj::Decimal(d)) => {
                out.push_str(&d.to_plain_string());
                return;
            }
            Some(HeapObj::Set(set)) => {
                out.push('[');
                for (i, key) in set.read().iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_vm(ctx, key.0, out, depth + 1);
                }
                out.push(']');
                return;
            }
            Some(HeapObj::EnumVariant(_)) => {
                write_variant(ctx, val, out);
                return;
            }
            Some(HeapObj::Buffer(_)) => raise("a buffer has no JSON form"),
            Some(HeapObj::Range(_)) => raise("a range has no JSON form"),
            Some(HeapObj::VmClosure(_) | HeapObj::NativeFn(..) | HeapObj::BoundMethod(_)) => {
                raise("a function has no JSON form")
            }
            Some(
                HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::Class(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            ) => raise("this value has no JSON form"),
            None => {
                if write_instance(ctx, val, out, depth) {
                    return;
                }
                raise("this value has no JSON form");
            }
        }
    }
    out.push_str("null");
}

fn write_variant(ctx: &ExecCtx, val: VmValue, out: &mut String) {
    match ctx.heap.enum_view(val) {
        Some(variant) if variant.def.plain => {
            write_quoted_str(variant.def.variant_name.as_ref(), out);
        }
        Some(_) => {
            raise("an enum variant with data has no JSON form");
            out.push_str("null");
        }
        None => {
            raise("this value has no JSON form");
            out.push_str("null");
        }
    }
}

fn write_instance(ctx: &ExecCtx, val: VmValue, out: &mut String, depth: usize) -> bool {
    let Some(inst) = ctx.heap.instance(val.as_heap()) else {
        return false;
    };
    let Some(class) = vn_types::ClassObj::find_by_id(inst.class_id) else {
        return false;
    };
    out.push('{');
    let mut first = true;
    for field in class.layout().fields.iter().filter(|f| f.public) {
        if !first {
            out.push(',');
        }
        first = false;
        write_quoted_str(field.name.as_ref(), out);
        out.push(':');
        let value = inst.read_field(field).unwrap_or_else(VmValue::null);
        write_json_vm(ctx, value, out, depth + 1);
    }
    out.push('}');
    true
}
