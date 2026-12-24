use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_instance(
    heap: &mut Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &'static TypeDesc,
    class: &vn_core::ClassRef,
    name: &str,
    fields: &'static [vn_core::type_desc::FieldDesc],
    scope: Option<&Scope>,
    visiting: &mut Visiting,
) -> VmValue {
    let Some(layout) = object_layout(heap, v) else {
        return v;
    };
    let Some(class) =
        crate::exec::reified::class_id(heap, class, name).and_then(vn_types::ClassObj::find_by_id)
    else {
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
        if !crate::exec::conform::fits_inside(heap, stack_floor, value, &field.ty, &enclosing) {
            return v;
        }
        values.push((field.name.as_str(), value));
    }
    let (at, _) = std::ops::DerefMut::deref_mut(heap).alloc_instance(&class);
    seal_instance(heap, at, desc, scope);
    let class_layout = class.layout();
    for (name, value) in values {
        let Some(slot) = class_layout.get_field(name) else {
            return v;
        };
        heap.store_field(at, &slot.clone(), value);
    }
    VmValue::from_heap(at)
}

pub(super) fn seal_instance(
    heap: &mut Heap,
    at: vn_types::HeapRef,
    desc: &'static TypeDesc,
    scope: Option<&Scope>,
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
            .map(|arg| crate::exec::reified::canonical(heap, arg, scope))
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

pub(super) fn named_variant(
    heap: &Heap,
    v: VmValue,
    class: &vn_core::ClassRef,
    enum_name: &str,
) -> VmValue {
    let Some(name) = heap.str_val(v) else {
        return v;
    };
    let Some(class) = crate::exec::reified::class_id(heap, class, enum_name)
        .and_then(vn_types::ClassObj::find_by_id)
    else {
        return v;
    };
    match class.get_static(&name) {
        Some(variant) if heap.enum_view(variant).is_some_and(|view| view.def.plain) => variant,
        Some(_) | None => v,
    }
}
