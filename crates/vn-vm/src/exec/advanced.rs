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
    held_kind(val, heap).map_or(vn_core::UNKNOWN, RuntimeKind::name)
}

pub fn answers(val: VmValue, query: vn_core::KindQuery, heap: &Heap) -> bool {
    match query {
        vn_core::KindQuery::Exactly(kind) => kind_test(val, kind, heap),
        vn_core::KindQuery::Form(form) => val.has_form(form),
    }
}

pub fn kind_test(val: VmValue, kind: RuntimeKind, heap: &Heap) -> bool {
    held_kind(val, heap).is_some_and(|held| held.name() == kind.name())
}

fn held_kind(val: VmValue, heap: &Heap) -> Option<RuntimeKind> {
    if val.is_null() {
        return Some(RuntimeKind::Null);
    }
    let held = crate::exec::reified::held_type(heap, val);
    if held != 0 {
        match heap.type_desc(held).as_deref() {
            Some(vn_core::TypeDesc::Num(kind)) => return Some(RuntimeKind::storage_of_num(*kind)),
            Some(vn_core::TypeDesc::Unique { .. }) => return Some(RuntimeKind::Unique),
            Some(_) | None => {}
        }
    }
    if val.is_bool() {
        return Some(RuntimeKind::Bool);
    }
    if val.is_int() {
        return Some(RuntimeKind::Int);
    }
    if val.is_f32() {
        return Some(RuntimeKind::F32);
    }
    if val.is_f64() {
        return Some(RuntimeKind::Float);
    }
    if val.is_u64() {
        return Some(RuntimeKind::U64);
    }
    if val.is_sso() {
        return Some(RuntimeKind::Str);
    }
    if val.is_char() {
        return Some(RuntimeKind::Char);
    }
    if val.is_variant() {
        return Some(RuntimeKind::Enum);
    }
    if val.is_heap() {
        let r = val.as_heap();
        return match heap.get(r) {
            Some(obj) => Some(obj.tag()),
            None if heap.instance(r).is_some() => Some(RuntimeKind::Object),
            None if heap.variant(r).is_some() => Some(RuntimeKind::Enum),
            None => None,
        };
    }
    None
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
