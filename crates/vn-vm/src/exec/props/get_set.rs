use vn_core::MemberKey;
use vn_types::value::ClassObj;

use super::intrinsic::{get_class, resolve_intrinsic_method_property};
use super::specialized::resolve_specialized_property;
use crate::error::{RuntimeError, VmResult};
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;

pub fn find_getter(obj: VmValue, key: &str, heap: &Heap) -> Option<VmValue> {
    if !obj.is_heap() {
        return get_class(obj, heap)?.find_accessor(vn_core::AccessorKind::Get, key);
    }
    match heap.get(obj.as_heap()) {
        Some(HeapObj::Object(o)) => o
            .borrow()
            .class()?
            .find_accessor(vn_core::AccessorKind::Get, key),
        Some(HeapObj::Class(cls)) => cls.find_static_accessor(vn_core::AccessorKind::Get, key),
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::EnumVariant(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => get_class(obj, heap)?.find_accessor(vn_core::AccessorKind::Get, key),
    }
}

pub fn find_setter(obj: VmValue, key: &str, heap: &Heap) -> Option<VmValue> {
    if !obj.is_heap() {
        return get_class(obj, heap)?.find_accessor(vn_core::AccessorKind::Set, key);
    }
    match heap.get(obj.as_heap()) {
        Some(HeapObj::Object(o)) => o
            .borrow()
            .class()?
            .find_accessor(vn_core::AccessorKind::Set, key),
        Some(HeapObj::Class(cls)) => cls.find_static_accessor(vn_core::AccessorKind::Set, key),
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::EnumVariant(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => get_class(obj, heap)?.find_accessor(vn_core::AccessorKind::Set, key),
    }
}

pub fn get_property(obj: VmValue, key: &str, heap: &mut Heap) -> VmResult<VmValue> {
    if obj.is_heap() {
        if let Some(HeapObj::Module(m)) = heap.get(obj.as_heap()) {
            return Ok(m
                .export_map
                .get(key)
                .and_then(|&s| m.get_slot(s))
                .unwrap_or(VmValue::null()));
        }
        if let Some(HeapObj::Class(cls)) = heap.get(obj.as_heap())
            && let Some(held) = cls.get_static(key)
        {
            return Ok(held);
        }
    }
    if let Some(nv) = resolve_own_data_property(obj, key, heap) {
        return Ok(nv);
    }
    if let Some(v) = resolve_intrinsic_method_property(obj, key, heap) {
        return Ok(v);
    }
    if let Some(v) = resolve_specialized_property(obj, key, heap) {
        return v.map_err(RuntimeError::new);
    }
    if obj.is_null() {
        return Err(RuntimeError::new(format!(
            "cannot read property '{}' of null",
            key
        )));
    }
    if !obj.is_heap() {
        return Err(RuntimeError::new(format!(
            "cannot read property '{}' of {}",
            key,
            crate::exec::advanced::kind_of_val(obj, heap)
        )));
    }
    Ok(VmValue::null())
}

pub fn get_property_maybe(obj: VmValue, key: &str, heap: &mut Heap) -> VmValue {
    get_property(obj, key, heap).unwrap_or(VmValue::null())
}

pub fn set_property(obj: VmValue, key: &str, val: VmValue, heap: &mut Heap) -> VmResult<()> {
    if !obj.is_heap() {
        return Err(RuntimeError::new(format!(
            "cannot set property '{}' on primitive",
            key
        )));
    }
    if matches!(
        heap.get(obj.as_heap()),
        Some(HeapObj::Module(_)) | Some(HeapObj::FrozenModule(_))
    ) {
        return Ok(());
    }
    let idx = obj.as_heap();
    if let Some(inst) = heap.instance(idx) {
        let cls = ClassObj::find_by_id(inst.class_id);
        let layout = cls.as_ref().map(|c| c.layout());
        let field = layout.as_ref().and_then(|l| l.get_field(key));
        if let Some(f) = field
            && heap.store_field(idx, f, val)
        {
            return Ok(());
        }
        return Err(RuntimeError::new(format!(
            "cannot set property '{}': no such field on class {:?}",
            key,
            cls.map(|c| c.name.clone())
        )));
    }
    match heap.get(idx).cloned() {
        Some(HeapObj::Object(o)) => {
            o.set_field_str(key, val);
            heap.write_barrier(idx, val);
            Ok(())
        }
        Some(HeapObj::EnumVariant(ev)) => {
            if let Some(slot) = ev.def.field_index(key) {
                if let Some(HeapObj::EnumVariant(target)) = heap.get_mut(idx)
                    && let Some(stored) = target.slots.get_mut(slot)
                {
                    *stored = val;
                }
                heap.write_barrier(idx, val);
            }
            Ok(())
        }
        Some(HeapObj::Class(c)) => {
            if !c.add_static(key, val) {
                return Err(RuntimeError::new(format!(
                    "cannot set property '{key}': class '{}' is frozen",
                    c.name
                )));
            }
            heap.write_barrier(idx, val);
            Ok(())
        }
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => Err(RuntimeError::new(format!(
            "cannot set property '{}': not an object",
            key
        ))),
    }
}

pub(super) fn resolve_own_data_property(obj: VmValue, key: &str, heap: &Heap) -> Option<VmValue> {
    if !obj.is_heap() {
        return None;
    }
    if let Some(inst) = heap.instance(obj.as_heap()) {
        let cls = ClassObj::find_by_id(inst.class_id)?;
        let layout = cls.layout();
        let f = layout.get_field(key)?;
        return inst.read_field(f);
    }
    match heap.get(obj.as_heap()).cloned() {
        Some(HeapObj::Object(o)) => o.get(key),
        Some(HeapObj::Array(a)) | Some(HeapObj::Tuple(a)) if key == MemberKey::Length.name() => {
            Some(VmValue::from_int(a.len() as i64))
        }
        Some(HeapObj::Buffer(b)) if key == MemberKey::Length.name() => {
            Some(VmValue::from_int(b.len() as i64))
        }
        Some(HeapObj::Range(r)) => {
            let int_bounds = r.elem == vn_types::value::RangeElem::Int;
            if int_bounds && key == MemberKey::Start.name() {
                Some(VmValue::from_int(r.start))
            } else if int_bounds && key == MemberKey::End.name() {
                Some(VmValue::from_int(r.end))
            } else if key == MemberKey::Length.name() {
                r.len().map(VmValue::from_int)
            } else {
                None
            }
        }
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::EnumVariant(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => None,
    }
}
