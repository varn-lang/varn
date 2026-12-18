use super::predicates::{inner_changes, project_aligned_fields, projects_as};
use super::{aligned_with, rebuild, ProjectionPlan, Scope, Visiting, PLANS};
use crate::exec::value_views::{elements, object_entries, object_layout};
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use std::sync::Arc;
use vn_core::{NumKind, TypeDesc};
use vn_types::value::ValueMap;
use vn_types::vm_value::float_of_width;

fn walk_needed(desc: &TypeDesc) -> bool {
    match desc.peeled() {
        TypeDesc::Array(_) | TypeDesc::Tuple(_) => true,
        TypeDesc::Nullable(inner) => walk_needed(inner),
        TypeDesc::Num(_)
        | TypeDesc::Null
        | TypeDesc::Union(_)
        | TypeDesc::Map(..)
        | TypeDesc::Class { .. }
        | TypeDesc::Enum { .. }
        | TypeDesc::Object(_)
        | TypeDesc::Enclosing { .. }
        | TypeDesc::Any
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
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
        | TypeDesc::Instance(_) => inner_changes(desc),
    }
}

fn changed_items<'d>(
    heap: &mut Heap,
    stack_floor: u64,
    items: &[VmValue],
    keeps_kind: bool,
    desc_of: impl Fn(usize) -> &'d TypeDesc,
    scope: Option<&Scope>,
    visiting: &mut Visiting<'_>,
) -> Option<Vec<VmValue>> {
    let mut changed: Option<Vec<VmValue>> = (!keeps_kind).then(|| Vec::with_capacity(items.len()));
    for (at, item) in items.iter().enumerate() {
        let projected = walk(heap, stack_floor, *item, desc_of(at), scope, visiting);
        match &mut changed {
            Some(out) => out.push(projected),
            None if !projected.bits_eq(*item) => {
                let mut out = Vec::with_capacity(items.len());
                out.extend_from_slice(&items[..at]);
                out.push(projected);
                changed = Some(out);
            }
            None => {}
        }
    }
    changed
}

pub(super) fn walk(
    heap: &mut Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    scope: Option<&Scope>,
    visiting: &mut Visiting<'_>,
) -> VmValue {
    if crate::frame::native_stack_low(stack_floor) || !walk_needed(desc) {
        return v;
    }
    match desc.peeled() {
        TypeDesc::Any
        | TypeDesc::Null
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Num(NumKind::Int(
            vn_core::IntKind::I8
            | vn_core::IntKind::I16
            | vn_core::IntKind::I32
            | vn_core::IntKind::I64
            | vn_core::IntKind::U8
            | vn_core::IntKind::U16
            | vn_core::IntKind::U32,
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
        | TypeDesc::Instance(_) => v,
        TypeDesc::Enum { witness, .. } => named_variant(heap, v, *witness, visiting),
        TypeDesc::Num(NumKind::Int(vn_core::IntKind::U64)) => super::to_u64(heap, v).unwrap_or(v),
        TypeDesc::BigInt if v.is_int() => heap.alloc_bigint(v.as_int().into()),
        TypeDesc::BigInt if v.is_u64() => heap.alloc_bigint(v.as_u64().into()),
        TypeDesc::Decimal if v.is_u64() => heap.alloc_decimal(v.as_u64().into()),
        TypeDesc::Decimal if v.is_int() => heap.alloc_decimal(v.as_int().into()),
        TypeDesc::Decimal if v.is_f64() => match v.as_f64().to_string().parse() {
            Ok(decimal) => heap.alloc_decimal(decimal),
            Err(_) => v,
        },
        TypeDesc::Decimal => match heap.bigint_of(v) {
            Some(big) => heap.alloc_decimal(big.into()),
            None => v,
        },
        TypeDesc::BigInt => v,
        TypeDesc::Num(NumKind::Float(width)) if v.is_int() => {
            float_of_width(*width, v.as_int() as f64)
        }
        TypeDesc::Num(NumKind::Float(width)) if v.is_f64() => float_of_width(*width, v.as_f64()),
        TypeDesc::Num(NumKind::Float(_)) => v,
        TypeDesc::Nullable(inner) => {
            if v.is_null() {
                v
            } else {
                walk(heap, stack_floor, v, inner, scope, visiting)
            }
        }
        TypeDesc::Union(alternatives) => {
            let inner = Scope {
                desc,
                parent: scope,
            };
            let scope = Some(&inner);
            match alternatives
                .iter()
                .find(|alternative| projects_as(heap, v, alternative, scope))
            {
                Some(alternative) => walk(heap, stack_floor, v, alternative, scope, visiting),
                None => v,
            }
        }
        TypeDesc::Array(inner) => {
            let keeps_kind =
                v.is_heap() && matches!(heap.get(v.as_heap()), Some(HeapObj::Array(_)));
            if keeps_kind && !inner_changes(inner) {
                return v;
            }
            let Some(items) = elements(heap, v) else {
                return v;
            };
            match changed_items(
                heap,
                stack_floor,
                &items,
                keeps_kind,
                |_| inner,
                scope,
                visiting,
            ) {
                Some(items) => heap.alloc_array_inferred_vm(items),
                None => v,
            }
        }
        TypeDesc::Tuple(slots) => {
            let Some(items) = elements(heap, v) else {
                return v;
            };
            if items.len() != slots.len() {
                return v;
            }
            let keeps_kind = matches!(heap.get(v.as_heap()), Some(HeapObj::Tuple(_)));
            if keeps_kind && !slots.iter().any(inner_changes) {
                return v;
            }
            match changed_items(
                heap,
                stack_floor,
                &items,
                keeps_kind,
                |at| &slots[at],
                scope,
                visiting,
            ) {
                Some(items) => heap.alloc_tuple_vm(items),
                None => v,
            }
        }
        TypeDesc::Map(key, inner) => {
            let entries = if let Some(entries) = object_entries(heap, v) {
                if !matches!(**key, TypeDesc::Str | TypeDesc::Any) {
                    return v;
                }
                entries
                    .into_iter()
                    .map(|(name, x)| (heap.alloc_str_interned(&name), x))
                    .collect::<Vec<_>>()
            } else if let Some(map) = heap.map_of(v) {
                map.read().iter().map(|(key, x)| (key.0, *x)).collect()
            } else {
                return v;
            };
            let mut map = ValueMap::with_capacity(entries.len());
            for (key, x) in entries {
                let x = walk(heap, stack_floor, x, inner, scope, visiting);
                map.insert(heap.canonical_map_key(key), x);
            }
            heap.alloc_map_vm(map)
        }
        TypeDesc::Class {
            witness, fields, ..
        } => build_instance(
            heap,
            stack_floor,
            v,
            desc,
            *witness,
            fields,
            scope,
            visiting,
        ),
        TypeDesc::Object(fields) => {
            if let Some(unchanged) =
                project_aligned_fields(heap, stack_floor, v, desc, fields, scope, visiting)
                && unchanged
            {
                return v;
            }
            let Some(layout) = object_layout(heap, v) else {
                return v;
            };
            let names = layout.names();
            let inner = Scope {
                desc,
                parent: scope,
            };
            if aligned_with(&layout.shape, fields, desc as *const TypeDesc as usize) {
                let values: Vec<VmValue> = layout
                    .values
                    .iter()
                    .zip(fields)
                    .map(|(x, field)| {
                        walk(heap, stack_floor, *x, &field.ty, Some(&inner), visiting)
                    })
                    .collect();
                return rebuild(heap, &layout, values);
            }
            if names
                .iter()
                .any(|name| !fields.iter().any(|field| field.name == **name))
            {
                return v;
            }
            let plan_key = (layout.shape.id, desc as *const TypeDesc as usize);
            let cached = PLANS.with(|plans| plans.borrow().get(&plan_key).cloned());
            let sources: Vec<(usize, Option<usize>)> = match &cached {
                Some(plan) => plan.sources.clone(),
                None => fields
                    .iter()
                    .enumerate()
                    .map(|(index, field)| {
                        let at = names.iter().position(|name| **name == *field.name);
                        (index, at)
                    })
                    .collect(),
            };
            let values: Vec<VmValue> = sources
                .iter()
                .map(|&(field, at)| match at {
                    Some(at) => walk(
                        heap,
                        stack_floor,
                        layout.values[at],
                        &fields[field].ty,
                        Some(&inner),
                        visiting,
                    ),
                    None => VmValue::null(),
                })
                .collect();
            if let Some(plan) = cached {
                return heap.alloc_object_with_shape(&plan.shape, values);
            }
            let pairs: Vec<(Arc<str>, VmValue)> = sources
                .iter()
                .zip(values)
                .map(|(&(field, at), value)| {
                    let name = match at {
                        Some(at) => Arc::clone(&names[at]),
                        None => Arc::from(fields[field].name.as_str()),
                    };
                    (name, value)
                })
                .collect();
            let rebuilt = heap.alloc_object_pairs(pairs);
            if let Some(HeapObj::Object(obj)) = heap.get(rebuilt.as_heap()) {
                let shape = std::rc::Rc::clone(obj.borrow().shape());
                if shape.class.is_none() && shape.ordered_names().len() == sources.len() {
                    PLANS.with(|plans| {
                        plans.borrow_mut().insert(
                            plan_key,
                            std::rc::Rc::new(ProjectionPlan { shape, sources }),
                        );
                    });
                }
            }
            rebuilt
        }
        TypeDesc::Enclosing { up, .. } => {
            let Some(mut target) = scope else {
                return v;
            };
            for _ in 0..*up {
                match target.parent {
                    Some(parent) => target = parent,
                    None => return v,
                }
            }
            let key = (v.raw_payload(), target.desc as *const TypeDesc);
            if !v.is_heap() || visiting.contains(key) {
                return v;
            }
            visiting.push(key);
            let projected = walk(heap, stack_floor, v, target.desc, target.parent, visiting);
            visiting.pop();
            projected
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_instance(
    heap: &mut Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    witness: u32,
    fields: &[vn_core::type_desc::FieldDesc],
    scope: Option<&Scope>,
    visiting: &mut Visiting<'_>,
) -> VmValue {
    let Some(layout) = object_layout(heap, v) else {
        return v;
    };
    let Some(class_value) = visiting.witnesses.get(witness as usize).copied() else {
        return v;
    };
    let Some(class_id) = heap
        .heap_ref(class_value)
        .and_then(|at| match heap.get(at) {
            Some(HeapObj::Class(class)) => Some(class.id),
            _ => None,
        })
    else {
        return v;
    };
    let Some(class) = vn_types::ClassObj::find_by_id(class_id) else {
        return v;
    };
    let names = layout.names();
    if class.layout().fields.len() != fields.len()
        || names
            .iter()
            .any(|name| !fields.iter().any(|field| field.name == **name))
    {
        return v;
    }
    let inner = Scope {
        desc,
        parent: scope,
    };
    let mut values = Vec::with_capacity(fields.len());
    for field in fields {
        let value = match names.iter().position(|name| **name == *field.name) {
            Some(at) => walk(
                heap,
                stack_floor,
                layout.values[at],
                &field.ty,
                Some(&inner),
                visiting,
            ),
            None if matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any) => VmValue::null(),
            None => return v,
        };
        let mut enclosing = vec![desc];
        let mut outer = scope;
        while let Some(frame) = outer {
            enclosing.push(frame.desc);
            outer = frame.parent;
        }
        if !crate::exec::conform::fits_inside(
            heap,
            stack_floor,
            value,
            &field.ty,
            &enclosing,
            visiting.witnesses,
        ) {
            return v;
        }
        values.push((field.name.as_str(), value));
    }
    let (at, _) = std::ops::DerefMut::deref_mut(heap).alloc_instance(&class);
    seal_instance(heap, at, desc, scope, visiting.witnesses);
    let class_layout = class.layout();
    for (name, value) in values {
        let Some(slot) = class_layout.get_field(name) else {
            return v;
        };
        heap.store_field(at, &slot.clone(), value);
    }
    VmValue::from_heap(at)
}

fn seal_instance(
    heap: &mut Heap,
    at: vn_types::HeapRef,
    desc: &TypeDesc,
    scope: Option<&Scope>,
    witnesses: &[VmValue],
) {
    let TypeDesc::Class {
        level,
        args,
        heritage,
        ..
    } = desc
    else {
        return;
    };
    let own = (!args.is_empty()).then_some((*level, args.as_slice()));
    let inherited = heritage
        .iter()
        .map(|binding| (binding.owner, binding.args.as_slice()));
    let mut bindings = Vec::new();
    for (owner, args) in own.into_iter().chain(inherited) {
        let args: Vec<TypeDesc> = args
            .iter()
            .map(|arg| crate::exec::reified::canonical(heap, arg, scope, witnesses))
            .collect();
        if !args.iter().all(TypeDesc::is_closed) {
            return;
        }
        bindings.push(vn_core::type_desc::Binding { owner, args });
    }
    if bindings.is_empty() {
        return;
    }
    let type_id = heap.intern_type(TypeDesc::Instance(bindings));
    heap.set_type_id(at, type_id);
}

fn named_variant(heap: &Heap, v: VmValue, witness: u32, visiting: &Visiting<'_>) -> VmValue {
    let Some(name) = heap.str_val(v) else {
        return v;
    };
    let Some(class_value) = visiting.witnesses.get(witness as usize).copied() else {
        return v;
    };
    let Some(HeapObj::Class(class)) = heap.heap_ref(class_value).and_then(|at| heap.get(at)) else {
        return v;
    };
    match class.get_static(&name) {
        Some(variant) if heap.enum_view(variant).is_some_and(|view| view.def.plain) => variant,
        Some(_) | None => v,
    }
}
