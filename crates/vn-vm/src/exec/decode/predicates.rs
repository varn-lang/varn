use super::{walk::walk, Scope, Visiting};
use crate::exec::value_views::object_entries;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use vn_core::{IntKind, NumKind, TypeDesc};

pub(super) fn inner_changes(desc: &TypeDesc) -> bool {
    match desc.peeled() {
        TypeDesc::Num(NumKind::Float(_) | NumKind::Int(IntKind::U64))
        | TypeDesc::Decimal
        | TypeDesc::BigInt
        | TypeDesc::Map(..)
        | TypeDesc::Class { .. }
        | TypeDesc::Enum { .. }
        | TypeDesc::Object(_)
        | TypeDesc::Enclosing { .. } => true,
        TypeDesc::Nullable(inner) | TypeDesc::Array(inner) => inner_changes(inner),
        TypeDesc::Tuple(slots) => slots.iter().any(inner_changes),
        TypeDesc::Union(alternatives) => alternatives.iter().any(inner_changes),
        TypeDesc::Any
        | TypeDesc::Erased
        | TypeDesc::Null
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Num(NumKind::Int(
            IntKind::I8
            | IntKind::I16
            | IntKind::I32
            | IntKind::I64
            | IntKind::U8
            | IntKind::U16
            | IntKind::U32,
        ))
        | TypeDesc::Bool
        | TypeDesc::Char
        | TypeDesc::Str
        | TypeDesc::Bytes
        | TypeDesc::Callable { .. }
        | TypeDesc::Handle { .. }
        | TypeDesc::Kind(_)
        | TypeDesc::Set(_)
        | TypeDesc::Args { .. }
        | TypeDesc::Param { .. }
        | TypeDesc::Interface { .. }
        | TypeDesc::Instance(_) => false,
    }
}

pub(super) fn projects_as(heap: &Heap, v: VmValue, desc: &TypeDesc, scope: Option<&Scope>) -> bool {
    match desc.peeled() {
        TypeDesc::Num(NumKind::Float(_)) => v.is_f64(),
        TypeDesc::Num(NumKind::Int(IntKind::U64)) => v.is_u64(),
        TypeDesc::Nullable(inner) => v.is_null() || projects_as(heap, v, inner, scope),
        TypeDesc::Union(alternatives) => alternatives
            .iter()
            .any(|alternative| projects_as(heap, v, alternative, scope)),
        TypeDesc::Array(_) | TypeDesc::Tuple(_) => {
            v.is_heap()
                && matches!(
                    heap.get(v.as_heap()),
                    Some(HeapObj::Array(_) | HeapObj::Tuple(_))
                )
        }
        TypeDesc::Map(..) => object_entries(heap, v).is_some() || heap.map_of(v).is_some(),
        TypeDesc::Enum { .. } => heap.is_string(v),
        TypeDesc::Object(_) | TypeDesc::Class { .. } => {
            v.is_heap() && matches!(heap.get(v.as_heap()), Some(HeapObj::Object(_)))
        }
        TypeDesc::Enclosing { up, .. } => {
            let Some(mut target) = scope else {
                return false;
            };
            for _ in 0..*up {
                match target.parent {
                    Some(parent) => target = parent,
                    None => return false,
                }
            }
            v.is_heap() && projects_as(heap, v, target.desc, target.parent)
        }
        TypeDesc::Any
        | TypeDesc::Erased
        | TypeDesc::Null
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Num(NumKind::Int(
            IntKind::I8
            | IntKind::I16
            | IntKind::I32
            | IntKind::I64
            | IntKind::U8
            | IntKind::U16
            | IntKind::U32,
        ))
        | TypeDesc::Bool
        | TypeDesc::Char
        | TypeDesc::Str
        | TypeDesc::Bytes
        | TypeDesc::Decimal
        | TypeDesc::BigInt
        | TypeDesc::Callable { .. }
        | TypeDesc::Handle { .. }
        | TypeDesc::Kind(_)
        | TypeDesc::Set(_)
        | TypeDesc::Args { .. }
        | TypeDesc::Param { .. }
        | TypeDesc::Interface { .. }
        | TypeDesc::Instance(_) => false,
    }
}

pub(super) fn project_aligned_fields(
    heap: &mut Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    fields: &[vn_core::type_desc::FieldDesc],
    scope: Option<&Scope>,
    visiting: &mut Visiting<'_>,
) -> Option<bool> {
    if !v.is_heap() {
        return None;
    }
    let Some(HeapObj::Object(obj)) = heap.get(v.as_heap()) else {
        return None;
    };
    {
        let obj = obj.borrow();
        if !super::aligned_with(obj.shape(), fields, desc as *const TypeDesc as usize) {
            return None;
        }
    }
    let inner = Scope {
        desc,
        parent: scope,
    };
    for (position, field) in fields.iter().enumerate() {
        if !inner_changes(&field.ty) {
            continue;
        }
        let x = match heap.get(v.as_heap()) {
            Some(HeapObj::Object(obj)) => {
                let obj = obj.borrow();
                obj.field_at(obj.shape().slot_at(position))?
            }
            _ => return None,
        };
        let projected = walk(heap, stack_floor, x, &field.ty, Some(&inner), visiting);
        if !projected.bits_eq(x) {
            return Some(false);
        }
    }
    Some(true)
}
