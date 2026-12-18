use crate::exec::advanced::{declares_interface, held_name, kind_of_val, type_test};
use crate::heap::{Birth, Heap, HeapObj};
use crate::value::VmValue;
use std::cell::RefCell;
use vn_core::ArrayStorage;
use vn_core::{IntKind, NumKind, RuntimeErrorKind, RuntimeKind, TypeDesc};
use vn_types::HeapRef;
use vn_types::{NativeCtx, NativeError, NativeFnResult, VmArray};

pub(crate) fn mismatch(message: String) -> NativeError {
    NativeError::rethrow(RuntimeErrorKind::TypeError, message, None)
}

fn descriptor_args(
    ctx: &mut dyn NativeCtx,
    args: &[VmValue],
) -> Result<(VmValue, String), NativeError> {
    let [value, desc, ..] = args else {
        return Err(mismatch("conform: missing type descriptor".to_string()));
    };
    let text = ctx
        .str_owned(*desc)
        .ok_or_else(|| mismatch("conform: type descriptor is not a string".to_string()))?;
    Ok((*value, text))
}

pub(crate) fn conform_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let (value, text) = descriptor_args(ctx, args)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.conform(value, &text, &args[2..]),
        None => Err(mismatch("conform: this context has no heap".to_string())),
    }
}

pub(crate) fn fits_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let (value, text) = descriptor_args(ctx, args)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary
            .fits(value, &text, &args[2..])
            .map(VmValue::from_bool),
        None => Err(mismatch("fits: this context has no heap".to_string())),
    }
}

pub(crate) fn fits_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token, witnesses @ ..] = args else {
        return Err(mismatch("fits-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => {
            let (text, witnesses) = boundary.close_type(*desc, [*receiver, *token], witnesses)?;
            boundary
                .fits(*value, &text, &witnesses)
                .map(VmValue::from_bool)
        }
        None => Err(mismatch("fits-in: this context has no heap".to_string())),
    }
}

pub(crate) fn reify_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, witnesses @ ..] = args else {
        return Err(mismatch("reify: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.reify(*value, *desc, witnesses),
        None => Err(mismatch("reify: this context has no heap".to_string())),
    }
}

pub(crate) use vn_types::cell::TYPE_UNPROVABLE as UNPROVABLE;

pub(crate) fn reify_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token, witnesses @ ..] = args else {
        return Err(mismatch("reify-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.reify_in(*value, *desc, [*receiver, *token], witnesses),
        None => Err(mismatch("reify-in: this context has no heap".to_string())),
    }
}

pub(crate) fn stamp_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, token] = args else {
        return Err(mismatch("stamp: expected a value and its type".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.stamp(*value, *token),
        None => Err(mismatch("stamp: this context has no heap".to_string())),
    }
}

pub(crate) fn merge_type_args_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [outer, own] = args else {
        return Err(mismatch("merge-type-args: expected two tokens".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.merge_type_args(*outer, *own),
        None => Err(mismatch(
            "merge-type-args: this context has no heap".to_string(),
        )),
    }
}

pub(crate) fn type_args_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [receiver, desc, token, witnesses @ ..] = args else {
        return Err(mismatch("type-args: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.type_args([*receiver, *token], *desc, witnesses),
        None => Err(mismatch("type-args: this context has no heap".to_string())),
    }
}

pub(crate) fn reify(
    heap: &Heap,
    stack_floor: u64,
    value: VmValue,
    desc: VmValue,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let Some(at) = heap
        .heap_ref(value)
        .filter(|&at| matches!(heap.type_id(at), 0 | UNPROVABLE))
    else {
        return Ok(value);
    };
    if !matches!(
        heap.get(at),
        Some(
            HeapObj::Array(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::VmClosure(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
        )
    ) {
        return Ok(value);
    }
    let text = heap.str_repr_borrowed(desc);
    let birth = match heap.birth(&text, witnesses, &[]) {
        Some(birth) => birth,
        None => {
            let parsed = parse_descriptor(&text)?;
            let born = if let TypeDesc::Nullable(inner) = &*parsed {
                inner
            } else {
                &*parsed
            };
            let birth = Birth {
                type_id: if born.is_closed() {
                    crate::exec::reified::identity(heap, born, None, witnesses)
                } else {
                    0
                },
                nested: born.holds_collections(),
            };
            heap.remember_birth(&text, witnesses, &[], birth);
            birth
        }
    };
    if birth.type_id == 0 {
        heap.set_type_id(at, UNPROVABLE);
        return Ok(value);
    }
    if birth.nested {
        let parsed = parse_descriptor(&text)?;
        if fit_as(heap, stack_floor, value, &parsed, witnesses, Trust::Static).is_some() {
            return Ok(value);
        }
    }
    heap.set_type_id(at, birth.type_id);
    Ok(value)
}

pub(crate) fn decode_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let (value, text) = descriptor_args(ctx, args)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.decode(value, &text, &args[2..]),
        None => Err(mismatch("decode: this context has no heap".to_string())),
    }
}

pub(crate) fn decode_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token, witnesses @ ..] = args else {
        return Err(mismatch("decode-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => {
            let (text, witnesses) = boundary.close_type(*desc, [*receiver, *token], witnesses)?;
            boundary.decode(*value, &text, &witnesses)
        }
        None => Err(mismatch("decode-in: this context has no heap".to_string())),
    }
}

fn settled_type(
    ctx: &mut dyn NativeCtx,
    desc: VmValue,
    sources: [VmValue; 2],
    witnesses: &[VmValue],
) -> Result<(String, Vec<VmValue>), NativeError> {
    let text = ctx
        .str_owned(desc)
        .ok_or_else(|| mismatch("parse: type descriptor is not a string".to_string()))?;
    if sources
        .iter()
        .all(|source| source.is_null() && source.token_type().is_none())
    {
        return Ok((text, witnesses.to_vec()));
    }
    match ctx.boundary_mut() {
        Some(boundary) => boundary.close_type(desc, sources, witnesses),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}

pub(crate) fn parse_typed_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [source, desc, receiver, token, witnesses @ ..] = args else {
        return Err(mismatch("parse: missing type descriptor".to_string()));
    };
    let (text, witnesses) = settled_type(ctx, *desc, [*receiver, *token], witnesses)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.parse_typed(*source, &text, &witnesses),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}

pub(crate) fn parse_csv_typed_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [source, delimiter, has_header, trim, desc, receiver, token, witnesses @ ..] = args else {
        return Err(mismatch("parse: missing type descriptor".to_string()));
    };
    let delimiter = ctx
        .str_owned(*delimiter)
        .ok_or_else(|| mismatch("parse: the delimiter is not a string".to_string()))?;
    let syntax = vn_types::str_util::CsvSyntax {
        delimiter: vn_types::str_util::csv_delimiter(&delimiter)?,
        has_header: has_header.as_bool(),
        trim: trim.as_bool(),
    };
    let (text, witnesses) = settled_type(ctx, *desc, [*receiver, *token], witnesses)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.parse_csv_typed(*source, syntax, &text, &witnesses),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}

pub(crate) fn parse_typed(
    ctx: &mut crate::exec::ctx::ExecCtx,
    text: VmValue,
    desc: &str,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let source = ctx
        .heap
        .str_val(text)
        .ok_or_else(|| mismatch("parse: expected a string".to_string()))?;
    let descriptor = parse_descriptor(desc)?;
    if let Some(value) = ctx.json_parse_typed(&source, &descriptor) {
        return Ok(value);
    }
    let parsed = ctx
        .json_parse(&source)
        .map_err(|e| NativeError::std(vn_core::StdErrorClass::Parse, e))?;
    decode(&mut ctx.heap, ctx.jit.stack_floor, parsed, desc, witnesses)
}

thread_local! {
    static DESCRIPTORS: RefCell<rustc_hash::FxHashMap<String, std::rc::Rc<TypeDesc>>> =
        RefCell::new(rustc_hash::FxHashMap::default());
}

pub(crate) fn parse_descriptor(text: &str) -> Result<std::rc::Rc<TypeDesc>, NativeError> {
    DESCRIPTORS.with(|cache| {
        if let Some(desc) = cache.borrow().get(text) {
            return Ok(std::rc::Rc::clone(desc));
        }
        let desc = std::rc::Rc::new(
            TypeDesc::decode(text)
                .ok_or_else(|| mismatch(format!("conform: malformed type descriptor '{text}'")))?,
        );
        cache
            .borrow_mut()
            .insert(text.to_owned(), std::rc::Rc::clone(&desc));
        Ok(desc)
    })
}

pub(crate) fn conform(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
    witnesses: &[VmValue],
) -> NativeFnResult {
    conform_to(
        heap,
        stack_floor,
        value,
        &*parse_descriptor(text)?,
        witnesses,
        Trust::Runtime,
    )
}

pub(crate) fn fits(
    heap: &Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
    witnesses: &[VmValue],
) -> Result<bool, NativeError> {
    let desc = parse_descriptor(text)?;
    Ok(fit(heap, stack_floor, value, &desc, witnesses).is_some())
}

pub(crate) fn decode(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let desc = parse_descriptor(text)?;
    let projected = crate::exec::decode::project(heap, stack_floor, value, &desc, witnesses);
    conform_to(
        heap,
        stack_floor,
        projected,
        &desc,
        witnesses,
        Trust::Static,
    )
}

fn conform_to(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    desc: &TypeDesc,
    witnesses: &[VmValue],
    trust: Trust,
) -> NativeFnResult {
    match fit_as(heap, stack_floor, value, desc, witnesses, trust) {
        Some(()) => Ok(value),
        None => Err(mismatch(format!(
            "type mismatch: expected '{desc}', got '{}'",
            held_name(value, heap)
        ))),
    }
}

fn num_is(cx: &Cx, v: VmValue, kind: NumKind) -> bool {
    if !num_fits(v, kind) {
        return false;
    }
    match v.type_bits() {
        0 => {
            kind.is_default_width()
                || cx.trust == Trust::Static
                || (kind == NumKind::Int(IntKind::U64) && v.is_u64())
        }
        id => cx
            .heap
            .type_desc(id)
            .is_some_and(|held| held.equivalent(&TypeDesc::Num(kind))),
    }
}

pub(crate) fn num_fits(v: VmValue, kind: NumKind) -> bool {
    match kind {
        NumKind::Int(IntKind::U64) => v.is_u64(),
        NumKind::Int(width) => v.is_int() && width.contains(i128::from(v.as_int())),
        NumKind::Float(width) => {
            v.is_f64() && {
                let x = v.as_f64();
                x.is_nan() || width.round(x) == x
            }
        }
    }
}

fn exact(holds: bool) -> Option<()> {
    holds.then_some(())
}

fn kind_is(heap: &Heap, v: VmValue, kind: RuntimeKind) -> bool {
    kind_of_val(v, heap) == kind.name()
}

pub(crate) fn fit(
    heap: &Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    witnesses: &[VmValue],
) -> Option<()> {
    fit_as(heap, stack_floor, v, desc, witnesses, Trust::Runtime)
}

pub(crate) fn fits_inside(
    heap: &Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    enclosing: &[&TypeDesc],
    witnesses: &[VmValue],
) -> bool {
    fn nest(
        cx: &Cx,
        v: VmValue,
        desc: &TypeDesc,
        enclosing: &[&TypeDesc],
        parent: Option<&Scope>,
    ) -> Option<()> {
        match enclosing.split_last() {
            Some((outer, rest)) => {
                let scope = Scope {
                    desc: outer,
                    parent,
                };
                nest(cx, v, desc, rest, Some(&scope))
            }
            None => fit_in(cx, v, desc, parent),
        }
    }
    let cx = Cx {
        trust: Trust::Static,
        stack_floor,
        heap,
        witnesses,
        visiting: RefCell::new(Vec::new()),
        views: RefCell::new(Vec::new()),
    };
    if nest(&cx, v, desc, enclosing, None).is_none() {
        return false;
    }
    for (at, type_id) in cx.views.into_inner() {
        heap.set_type_id(at, type_id);
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trust {
    Static,
    Runtime,
}

fn fit_as(
    heap: &Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &TypeDesc,
    witnesses: &[VmValue],
    trust: Trust,
) -> Option<()> {
    let cx = Cx {
        trust,
        stack_floor,
        heap,
        witnesses,
        visiting: RefCell::new(Vec::new()),
        views: RefCell::new(Vec::new()),
    };
    fit_in(&cx, v, desc, None)?;
    for (at, type_id) in cx.views.into_inner() {
        heap.set_type_id(at, type_id);
    }
    Some(())
}

struct Cx<'a> {
    trust: Trust,
    stack_floor: u64,
    heap: &'a Heap,
    witnesses: &'a [VmValue],
    visiting: RefCell<Vec<(u64, *const TypeDesc)>>,
    views: RefCell<Vec<(HeapRef, u32)>>,
}

pub(crate) struct Scope<'a> {
    pub(crate) desc: &'a TypeDesc,
    pub(crate) parent: Option<&'a Scope<'a>>,
}

impl Cx<'_> {
    fn sealed(&self, v: VmValue, desc: &TypeDesc, scope: Option<&Scope>) -> Option<()> {
        let wanted = crate::exec::reified::canonical(self.heap, desc, scope, self.witnesses);
        if !wanted.is_closed() {
            return Some(());
        }
        let held = match crate::exec::reified::held_type(self.heap, v) {
            0 | UNPROVABLE => return exact(self.trust == Trust::Static),
            type_id => self.heap.type_desc(type_id),
        };
        exact(held.is_some_and(|held| crate::exec::subtype::is_subtype(&held, &wanted)))
    }

    fn view(
        &self,
        at: HeapRef,
        desc: &TypeDesc,
        scope: Option<&Scope>,
        holds_its_contents: impl FnOnce() -> bool,
    ) -> Option<()> {
        if !desc.is_closed() {
            return exact(holds_its_contents());
        }
        let wanted = crate::exec::reified::identity(self.heap, desc, scope, self.witnesses);
        let stamped = match self.heap.type_id(at) {
            UNPROVABLE if self.trust == Trust::Static => 0,
            type_id => type_id,
        };
        let known = match stamped {
            0 => self
                .views
                .borrow()
                .iter()
                .find(|(seen, _)| *seen == at)
                .map(|(_, type_id)| *type_id),
            type_id => Some(type_id),
        };
        if let Some(known) = known {
            return exact(known == wanted);
        }
        self.views.borrow_mut().push((at, wanted));
        exact(holds_its_contents())
    }
}

fn fit_in(cx: &Cx, v: VmValue, desc: &TypeDesc, scope: Option<&Scope>) -> Option<()> {
    if crate::frame::native_stack_low(cx.stack_floor) {
        return None;
    }
    let heap = cx.heap;
    let witnesses = cx.witnesses;
    match desc {
        TypeDesc::Any | TypeDesc::Erased | TypeDesc::Param { .. } => Some(()),
        TypeDesc::Instance(_) => None,
        TypeDesc::Literal(value) => exact(match value {
            vn_core::TypeLiteral::Int(n) => v.is_int() && v.as_int() == *n,
            vn_core::TypeLiteral::Bool(b) => v.is_bool() && v.as_bool() == *b,
            vn_core::TypeLiteral::Char(c) => v.as_char() == Some(*c),
            vn_core::TypeLiteral::Str(s) => {
                heap.is_string(v) && heap.str_repr_borrowed(v).as_ref() == s
            }
        }),
        TypeDesc::Num(kind) => exact(num_is(cx, v, *kind)),
        TypeDesc::Unique { base, .. } => match crate::exec::reified::held_type(heap, v) {
            0 => {
                if cx.trust != Trust::Static {
                    return None;
                }
                fit_in(cx, v, base, scope)
            }
            id => exact(
                heap.type_desc(id)
                    .is_some_and(|stamped| stamped.equivalent(desc)),
            ),
        },
        TypeDesc::Bool => exact(v.is_bool()),
        TypeDesc::Str => exact(heap.is_string(v)),
        TypeDesc::Char => exact(kind_is(heap, v, RuntimeKind::Char)),
        TypeDesc::Bytes => exact(kind_is(heap, v, RuntimeKind::Bytes)),
        TypeDesc::Decimal => exact(kind_is(heap, v, RuntimeKind::Decimal)),
        TypeDesc::BigInt => exact(kind_is(heap, v, RuntimeKind::BigInt)),
        TypeDesc::Kind(kind) => exact(kind_is(heap, v, *kind)),
        TypeDesc::Callable { .. } => {
            if kind_is(heap, v, RuntimeKind::Class) {
                return Some(());
            }
            if !kind_is(heap, v, RuntimeKind::Function) {
                return None;
            }
            cx.sealed(v, desc, scope)
        }
        TypeDesc::Handle { kind, .. } => {
            if !kind_is(heap, v, *kind) {
                return None;
            }
            cx.sealed(v, desc, scope)
        }
        TypeDesc::Array(el) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Array(arr)) = heap.get(v.as_heap()) else {
                return None;
            };
            cx.view(v.as_heap(), desc, scope, || {
                fit_elements(cx, arr, el, scope)
            })
        }
        TypeDesc::Tuple(els) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Tuple(arr)) = heap.get(v.as_heap()) else {
                return None;
            };
            if arr.len() != els.len() {
                return None;
            }
            for (i, el) in els.iter().enumerate() {
                fit_in(cx, arr.get_vm(i)?, el, scope)?;
            }
            Some(())
        }
        TypeDesc::Map(key, val) => {
            let map = heap.map_of(v)?;
            cx.view(v.as_heap(), desc, scope, || {
                map.read().iter().all(|(k, x)| {
                    fit_in(cx, k.0, key, scope).is_some() && fit_in(cx, *x, val, scope).is_some()
                })
            })
        }
        TypeDesc::Set(el) => {
            let set = heap.set_of(v)?;
            cx.view(v.as_heap(), desc, scope, || {
                set.read()
                    .iter()
                    .all(|k| fit_in(cx, k.0, el, scope).is_some())
            })
        }
        TypeDesc::Class {
            witness,
            level,
            args,
            ..
        } => {
            let class = *witnesses.get(*witness as usize)?;
            if !(class.is_null() || type_test(v, class, heap)) {
                return None;
            }
            let class_id = class_identity(heap, class);
            exact(carries_arguments(cx, v, class_id, *level, args, scope))
        }
        TypeDesc::Enum {
            witness,
            name,
            args,
        } => {
            let view = heap.enum_view(v)?;
            let class = *witnesses.get(*witness as usize)?;
            let named = if class.is_null() {
                view.def.enum_name.as_ref() == name.as_str()
            } else {
                type_test(v, class, heap)
            };
            let class_id = class_identity(heap, class);
            exact(named && carries_arguments(cx, v, class_id, 0, args, scope))
        }
        TypeDesc::Nullable(inner) => {
            if v.is_null() {
                Some(())
            } else {
                fit_in(cx, v, inner, scope)
            }
        }
        TypeDesc::Null => exact(v.is_null()),
        TypeDesc::Union(alternatives) => {
            let inner = Scope {
                desc,
                parent: scope,
            };
            alternatives.iter().find_map(|alternative| {
                let proven = cx.views.borrow().len();
                let outcome = fit_in(cx, v, alternative, Some(&inner));
                if outcome.is_none() {
                    cx.views.borrow_mut().truncate(proven);
                }
                outcome
            })
        }
        TypeDesc::Args { fixed, rest } => {
            if !v.is_heap() {
                return Some(());
            }
            let Some(HeapObj::Array(arr) | HeapObj::Tuple(arr)) = heap.get(v.as_heap()) else {
                return Some(());
            };
            for i in 0..arr.len() {
                let Some(expected) = fixed.get(i).or(rest.as_deref()) else {
                    break;
                };
                fit_in(cx, arr.get_vm(i)?, expected, scope)?;
            }
            Some(())
        }
        TypeDesc::Object(fields) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Object(obj)) = heap.get(v.as_heap()) else {
                return None;
            };
            let obj = obj.borrow();
            let inner = Scope {
                desc,
                parent: scope,
            };
            let scope = Some(&inner);
            if crate::exec::decode::aligned_with(
                obj.shape(),
                fields,
                desc as *const TypeDesc as usize,
            ) {
                for (position, field) in fields.iter().enumerate() {
                    let slot = obj.shape().slot_at(position);
                    let Some(x) = obj.field_at(slot).filter(|x| !x.is_null()) else {
                        if field.optional
                            || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any)
                        {
                            continue;
                        }
                        return None;
                    };
                    fit_in(cx, x, &field.ty, scope)?;
                }
                return Some(());
            }
            for field in fields {
                let x = obj.get_field(&field.name)?;
                if x.is_null() {
                    if field.optional || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any) {
                        continue;
                    }
                    return None;
                }
                fit_in(cx, x, &field.ty, scope)?;
            }
            exact(fields.len() == obj.shape().property_names.len())
        }
        TypeDesc::Interface { key, .. } => exact(declares_interface(heap, v, key)),
        TypeDesc::Enclosing { up, .. } => {
            let mut target = scope?;
            for _ in 0..*up {
                target = target.parent?;
            }
            let key = (v.raw_payload(), target.desc as *const TypeDesc);
            if v.is_heap() {
                if cx.visiting.borrow().contains(&key) {
                    return Some(());
                }
                cx.visiting.borrow_mut().push(key);
            }
            let outcome = fit_in(cx, v, target.desc, target.parent);
            if v.is_heap() {
                cx.visiting.borrow_mut().pop();
            }
            outcome
        }
    }
}

fn class_identity(heap: &Heap, class: VmValue) -> u32 {
    if let Some(at) = heap.heap_ref(class)
        && let Some(HeapObj::Class(class)) = heap.get(at)
    {
        return class.id;
    }
    u32::MAX
}

fn carries_arguments(
    cx: &Cx,
    v: VmValue,
    class: u32,
    level: u32,
    wanted: &[TypeDesc],
    scope: Option<&Scope>,
) -> bool {
    if wanted.is_empty() {
        return true;
    }
    if !wanted.iter().all(TypeDesc::is_closed) {
        return false;
    }
    let sealed = match cx.heap.heap_ref(v) {
        Some(at) => cx.heap.type_id(at),
        None => v.type_bits(),
    };
    let Some(TypeDesc::Instance(bindings)) = cx.heap.type_desc(sealed) else {
        return false;
    };
    let Some(held) = bindings.iter().find(|binding| binding.owner == level) else {
        return false;
    };
    let wanted: Vec<TypeDesc> = wanted
        .iter()
        .map(|arg| crate::exec::reified::canonical(cx.heap, arg, scope, cx.witnesses))
        .collect();
    crate::exec::subtype::arguments_fit(class, &held.args, &wanted)
}

fn fit_elements(cx: &Cx, arr: &VmArray, el: &TypeDesc, scope: Option<&Scope>) -> bool {
    let storage = arr.repr().storage();
    let unboxed_fits = match storage {
        ArrayStorage::Int
        | ArrayStorage::Float
        | ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32
        | ArrayStorage::F32
        | ArrayStorage::U64 => {
            matches!(el, TypeDesc::Num(kind) if ArrayStorage::of_num(*kind) == storage)
        }
        ArrayStorage::Char => matches!(el, TypeDesc::Char),
        ArrayStorage::Bool => matches!(el, TypeDesc::Bool),
        ArrayStorage::Ref | ArrayStorage::Boxed => false,
    };
    if unboxed_fits || el.is_any() {
        return true;
    }
    for i in 0..arr.len() {
        let Some(x) = arr.get_vm(i) else {
            return false;
        };
        if fit_in(cx, x, el, scope).is_none() {
            return false;
        }
    }
    true
}
