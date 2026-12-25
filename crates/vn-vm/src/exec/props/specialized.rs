use vn_core::MemberKey;

use crate::heap::{Heap, HeapInner, HeapObj};
use crate::value::VmValue;

pub(super) fn resolve_specialized_property(
    obj: VmValue,
    key: &str,
    heap: &mut Heap,
) -> Option<Result<VmValue, String>> {
    if obj.is_sso() {
        if key == MemberKey::Length.name() {
            return Some(Ok(VmValue::from_int(heap.str_repr(obj).len() as i64)));
        }
        return None;
    }
    if let Some(view) = heap.enum_view(obj) {
        let def = view.def;
        let held = def
            .field_index(key)
            .and_then(|i| view.slots.get(i).copied());
        return enum_variant_property(def, held, key, heap);
    }
    if !obj.is_heap() {
        return None;
    }
    match heap.get(obj.as_heap()) {
        Some(HeapObj::Class(cls)) => cls.get_static(key).or_else(|| cls.find_method(key)).map(Ok),
        Some(HeapObj::Array(arr)) => {
            if key == MemberKey::Length.name() {
                return Some(Ok(VmValue::from_int(arr.len() as i64)));
            }
            let n = key.parse::<usize>().ok()?;
            Some(
                arr.get_vm(n)
                    .ok_or_else(|| format!("index {n} out of bounds for array")),
            )
        }
        Some(HeapObj::Str(..)) => {
            if key == MemberKey::Length.name() {
                return Some(Ok(VmValue::from_int(heap.str_repr(obj).len() as i64)));
            }
            None
        }
        Some(HeapObj::Buffer(b)) => {
            if key == MemberKey::Length.name() {
                return Some(Ok(VmValue::from_int(b.len() as i64)));
            }
            None
        }
        Some(HeapObj::Map(m)) => {
            let m = *m;
            let found = heap
                .lookup_str_map_key(key)
                .and_then(|k| m.read().get(&k).copied());
            found.map(Ok)
        }
        Some(
            HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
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
        | None => None,
    }
}

fn enum_variant_property(
    def: &vn_types::value::VariantDef,
    held: Option<VmValue>,
    key: &str,
    heap: &mut Heap,
) -> Option<Result<VmValue, String>> {
    match MemberKey::of(key) {
        Some(MemberKey::Tag) | Some(MemberKey::RawValue) => Some(Ok(VmValue::from_int(def.tag))),
        Some(MemberKey::VariantName) | Some(MemberKey::Name) => {
            Some(Ok(HeapInner::alloc_str(heap, &*def.variant_name)))
        }
        Some(
            MemberKey::Value0
            | MemberKey::From
            | MemberKey::Length
            | MemberKey::Size
            | MemberKey::Get
            | MemberKey::Has
            | MemberKey::Set
            | MemberKey::Add
            | MemberKey::Variant
            | MemberKey::Callable
            | MemberKey::ToString
            | MemberKey::ValueOf
            | MemberKey::IterNext
            | MemberKey::IterClose
            | MemberKey::GeneratorResume
            | MemberKey::GeneratorDone
            | MemberKey::Push
            | MemberKey::Pop
            | MemberKey::Shift
            | MemberKey::Unshift
            | MemberKey::Slice
            | MemberKey::Map
            | MemberKey::Filter
            | MemberKey::Reduce
            | MemberKey::ForEach
            | MemberKey::Every
            | MemberKey::Some
            | MemberKey::Find
            | MemberKey::FindIndex
            | MemberKey::Reserve
            | MemberKey::Sort
            | MemberKey::ToSorted
            | MemberKey::Join
            | MemberKey::IndexOf
            | MemberKey::Includes
            | MemberKey::Split
            | MemberKey::Class
            | MemberKey::Type
            | MemberKey::Fields
            | MemberKey::Methods
            | MemberKey::Keys
            | MemberKey::Values
            | MemberKey::Entries
            | MemberKey::HasOwn
            | MemberKey::Repeat
            | MemberKey::PadStart
            | MemberKey::PadEnd
            | MemberKey::Start
            | MemberKey::End
            | MemberKey::StartsWith
            | MemberKey::EndsWith
            | MemberKey::CharCodeAt
            | MemberKey::Substring
            | MemberKey::At
            | MemberKey::LastIndexOf
            | MemberKey::Message
            | MemberKey::Stack
            | MemberKey::Cause
            | MemberKey::IsStatic
            | MemberKey::IsPrivate
            | MemberKey::Inclusive
            | MemberKey::Iter
            | MemberKey::Chars
            | MemberKey::ToArray
            | MemberKey::Stride,
        )
        | None => held.map(Ok),
    }
}
