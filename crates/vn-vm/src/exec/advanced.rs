use crate::error::{RuntimeError, VmResult};
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use vn_core::RuntimeKind;
use vn_types::{ClassObj, NativeCtx};

pub(crate) fn held_name(val: VmValue, heap: &Heap) -> String {
    let held = crate::exec::reified::held_type(heap, val);
    if held != 0
        && let Some(desc) = heap.type_desc(held)
        && desc.is_closed()
        && !matches!(
            *desc,
            vn_core::TypeDesc::Num(_)
                | vn_core::TypeDesc::Unique { .. }
                | vn_core::TypeDesc::Instance(_)
        )
    {
        return desc.to_string();
    }
    kind_of_val(val, heap).to_string()
}

pub(crate) fn kind_of_val(val: VmValue, heap: &Heap) -> &'static str {
    if val.is_null() {
        return RuntimeKind::Null.name();
    }
    let held = crate::exec::reified::held_type(heap, val);
    if held != 0 {
        match heap.type_desc(held).as_deref() {
            Some(vn_core::TypeDesc::Num(kind)) => return kind.name(),
            Some(vn_core::TypeDesc::Unique { .. }) => return RuntimeKind::Unique.name(),
            Some(_) | None => {}
        }
    }
    if val.is_bool() {
        return RuntimeKind::Bool.name();
    }
    if val.is_int() {
        return RuntimeKind::Int.name();
    }
    if val.is_f32() {
        return RuntimeKind::F32.name();
    }
    if val.is_f64() {
        return RuntimeKind::Float.name();
    }
    if val.is_u64() {
        return RuntimeKind::U64.name();
    }
    if val.is_sso() {
        return RuntimeKind::Str.name();
    }
    if val.is_char() {
        return RuntimeKind::Char.name();
    }
    if val.is_variant() {
        return RuntimeKind::Enum.name();
    }
    if val.is_heap() {
        let r = val.as_heap();
        return match heap.get(r) {
            Some(obj) => obj.tag().name(),
            None if heap.instance(r).is_some() => RuntimeKind::Object.name(),
            None if heap.variant(r).is_some() => RuntimeKind::Enum.name(),
            None => vn_core::UNKNOWN,
        };
    }
    vn_core::UNKNOWN
}

pub fn type_test(obj: VmValue, class_nv: VmValue, heap: &Heap) -> bool {
    if !class_nv.is_heap() {
        return false;
    }
    let cls = match heap.get(class_nv.as_heap()) {
        Some(HeapObj::Class(c)) => c,
        Some(
            HeapObj::Str(..)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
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
        | None => return false,
    };
    class_test(obj, cls, heap)
}

pub fn class_test(obj: VmValue, cls: &ClassObj, heap: &Heap) -> bool {
    if obj.is_heap()
        && heap
            .instance(obj.as_heap())
            .is_some_and(|inst| inst.class_id == cls.id)
    {
        return true;
    }
    match cls.name.as_str() {
        n if n == vn_core::RuntimeKind::Str.name() => {
            return obj.is_sso()
                || (obj.is_heap() && matches!(heap.get(obj.as_heap()), Some(HeapObj::Str(..))))
        }
        n if n == vn_core::RuntimeKind::Int.name() => {
            return obj.is_int()
                || (obj.is_f64() && {
                    let f = obj.as_f64();
                    f == f.floor()
                })
        }
        n if n == vn_core::RuntimeKind::U64.name() => return obj.is_u64(),
        n if n == vn_core::RuntimeKind::F32.name() => return obj.is_f32(),
        n if n == vn_core::RuntimeKind::Float.name() => {
            return obj.kind() == vn_types::vm_value::KIND_FLOAT || obj.is_int()
        }
        n if n == vn_core::RuntimeKind::Bool.name() => return obj.is_bool(),
        n if n == vn_core::RuntimeKind::Null.name() => return obj.is_null(),
        n if n == vn_core::RuntimeKind::Char.name() => return obj.is_char(),
        n if n == vn_core::RuntimeKind::Decimal.name() => {
            return obj.is_heap() && matches!(heap.get(obj.as_heap()), Some(HeapObj::Decimal(_)))
        }
        _ => {}
    }
    if let Some(variant) = heap.enum_view(obj) {
        return variant.class_id == cls.id;
    }
    let mut cur = object_class(obj, heap);
    while let Some(c) = cur {
        if c.id == cls.id {
            return true;
        }
        cur = c.superclass.borrow().clone();
    }
    false
}

pub fn object_class(obj: VmValue, heap: &Heap) -> Option<std::rc::Rc<ClassObj>> {
    if !obj.is_heap() {
        return None;
    }
    if let Some(inst) = heap.instance(obj.as_heap()) {
        return ClassObj::find_by_id(inst.class_id);
    }
    match heap.get(obj.as_heap()) {
        Some(
            HeapObj::Object(_)
            | HeapObj::Str(..)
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
            | HeapObj::Range(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => None,
    }
}

pub fn declares_interface(heap: &Heap, obj: VmValue, key: &str) -> bool {
    let mut cur = match heap.enum_view(obj) {
        Some(variant) => ClassObj::find_by_id(variant.class_id),
        None => object_class(obj, heap),
    };
    while let Some(c) = cur {
        if c.layout
            .borrow()
            .implements
            .iter()
            .any(|k| k.as_ref() == key)
        {
            return true;
        }
        cur = c.superclass.borrow().clone();
    }
    false
}

pub fn op_in(key: VmValue, obj: VmValue, heap: &Heap) -> bool {
    if !obj.is_heap() {
        return false;
    }
    let key_s = heap.str_repr(key);
    match heap.get(obj.as_heap()) {
        Some(HeapObj::Object(o)) => o.borrow().contains_key(&key_s),
        Some(HeapObj::Array(a)) => {
            if let Ok(idx) = key_s.parse::<usize>() {
                return idx < a.len();
            }
            false
        }
        Some(HeapObj::Map(m)) => heap
            .lookup_map_key(key)
            .is_some_and(|k| m.read().contains_key(&k)),
        Some(
            HeapObj::Str(..)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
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
        | None => false,
    }
}

pub(crate) fn is_array(val: VmValue, heap: &Heap) -> bool {
    val.is_heap() && matches!(heap.get(val.as_heap()), Some(HeapObj::Array(_)))
}

pub fn assert_not_null(val: VmValue) -> VmResult<()> {
    if val.is_null() {
        Err(RuntimeError::new(
            "the value is null: '!' claimed it was present",
        ))
    } else {
        Ok(())
    }
}

pub fn get_enum_name(val: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    let Some(view) = heap.enum_view(val) else {
        return Err(RuntimeError::new("OpGetEnumName: not an enum variant"));
    };
    let name = view.def.variant_name.clone();
    Ok(crate::heap::HeapInner::alloc_str(heap, &name))
}

pub fn instance_class(val: VmValue, heap: &Heap) -> VmValue {
    let id = heap.instance_of(val).map(|instance| instance.class_id);
    VmValue::from_int(id.map_or(vn_types::ssa::NOT_AN_INSTANCE, i64::from))
}

pub fn class_identity(val: VmValue, heap: &Heap) -> VmValue {
    let id = if val.is_heap()
        && let Some(HeapObj::Class(class)) = heap.get(val.as_heap())
    {
        i64::from(class.id)
    } else {
        vn_types::ssa::NOT_A_CLASS
    };
    VmValue::from_int(id)
}

pub fn get_enum_tag(val: VmValue, heap: &Heap) -> VmResult<VmValue> {
    if let Some(view) = heap.enum_view(val) {
        return Ok(VmValue::from_int(view.tag()));
    }
    Err(RuntimeError::new("OpGetEnumTag: not an enum variant"))
}
