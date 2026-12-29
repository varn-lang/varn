use crate::exec::advanced::{class_test, declares_interface, held_name, kind_test};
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

pub(crate) use vn_types::cell::TYPE_UNPROVABLE as UNPROVABLE;
mod natives;
pub(crate) use natives::*;
mod fitting;
use fitting::*;
mod remembered;
pub(crate) use remembered::fits_token;

pub(crate) fn reify(
    heap: &Heap,
    stack_floor: u64,
    value: VmValue,
    desc: VmValue,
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
    let birth = match heap.birth(&text, &[]) {
        Some(birth) => birth,
        None => {
            let parsed = parse_descriptor(&text)?;
            let born = if let TypeDesc::Nullable(inner) = parsed {
                inner
            } else {
                parsed
            };
            let birth = Birth {
                type_id: crate::exec::reified::identity(heap, born, None),
                nested: born.holds_collections(),
            };
            heap.remember_birth(&text, &[], birth);
            birth
        }
    };
    if birth.type_id == 0 {
        heap.set_type_id(at, UNPROVABLE);
        return Ok(value);
    }
    if birth.nested {
        let parsed = parse_descriptor(&text)?;
        if fit_as(heap, stack_floor, value, parsed, Trust::Static).is_some() {
            return Ok(value);
        }
    }
    heap.set_type_id(at, birth.type_id);
    Ok(value)
}

pub(crate) fn parse_typed(
    ctx: &mut crate::exec::ctx::ExecCtx,
    text: VmValue,
    desc: &str,
) -> NativeFnResult {
    let source = ctx
        .heap
        .str_val(text)
        .ok_or_else(|| mismatch("parse: expected a string".to_string()))?;
    let descriptor = parse_descriptor(desc)?;
    if let Some(value) = ctx.json_parse_typed(&source, descriptor) {
        return Ok(value);
    }
    let parsed = ctx
        .json_parse(&source)
        .map_err(|e| NativeError::std(vn_core::StdErrorClass::Parse, e))?;
    decode(&mut ctx.heap, ctx.jit.stack_floor, parsed, desc)
}

type Descriptors = rustc_hash::FxHashMap<String, &'static TypeDesc>;

static SHARED: std::sync::LazyLock<std::sync::Mutex<Descriptors>> =
    std::sync::LazyLock::new(Default::default);

thread_local! {
    static DESCRIPTORS: RefCell<Descriptors> = RefCell::new(Descriptors::default());
}

fn shared_descriptor(text: &str) -> Option<&'static TypeDesc> {
    let mut shared = SHARED.lock().unwrap_or_else(|held| held.into_inner());
    if let Some(desc) = shared.get(text) {
        return Some(desc);
    }
    let desc: &'static TypeDesc = Box::leak(Box::new(TypeDesc::decode(text)?));
    shared.insert(text.to_owned(), desc);
    Some(desc)
}

pub(crate) fn parse_descriptor(text: &str) -> Result<&'static TypeDesc, NativeError> {
    DESCRIPTORS.with(|cache| {
        if let Some(desc) = cache.borrow().get(text) {
            return Ok(*desc);
        }
        let desc = shared_descriptor(text)
            .ok_or_else(|| mismatch(format!("conform: malformed type descriptor '{text}'")))?;
        cache.borrow_mut().insert(text.to_owned(), desc);
        Ok(desc)
    })
}

pub(crate) fn conform(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
) -> NativeFnResult {
    conform_to(
        heap,
        stack_floor,
        value,
        parse_descriptor(text)?,
        Trust::Runtime,
    )
}

pub(crate) fn fits(
    heap: &Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
) -> Result<bool, NativeError> {
    let desc = parse_descriptor(text)?;
    Ok(fit(heap, stack_floor, value, desc).is_some())
}

pub(crate) fn decode(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    text: &str,
) -> NativeFnResult {
    let desc = parse_descriptor(text)?;
    let projected = crate::exec::decode::project(heap, stack_floor, value, desc);
    conform_to(heap, stack_floor, projected, desc, Trust::Static)
}

fn conform_to(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    desc: &'static TypeDesc,
    trust: Trust,
) -> NativeFnResult {
    match fit_as(heap, stack_floor, value, desc, trust) {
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
    kind_test(v, kind, heap)
}

pub(crate) fn fit(
    heap: &Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &'static TypeDesc,
) -> Option<()> {
    fit_as(heap, stack_floor, v, desc, Trust::Runtime)
}

pub(crate) fn fits_inside(
    heap: &Heap,
    stack_floor: u64,
    v: VmValue,
    desc: &'static TypeDesc,
    enclosing: &[&'static TypeDesc],
) -> bool {
    fn nest(
        cx: &Cx,
        v: VmValue,
        desc: &'static TypeDesc,
        enclosing: &[&'static TypeDesc],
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
    desc: &'static TypeDesc,
    trust: Trust,
) -> Option<()> {
    let cx = Cx {
        trust,
        stack_floor,
        heap,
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
    visiting: RefCell<Vec<(u64, *const TypeDesc)>>,
    views: RefCell<Vec<(HeapRef, u32)>>,
}

pub(crate) struct Scope<'a> {
    pub(crate) desc: &'static TypeDesc,
    pub(crate) parent: Option<&'a Scope<'a>>,
}

impl Cx<'_> {
    fn sealed(&self, v: VmValue, desc: &'static TypeDesc, scope: Option<&Scope>) -> Option<()> {
        let wanted = crate::exec::reified::identity(self.heap, desc, scope);
        let Some(expected) = self.heap.type_desc(wanted) else {
            return Some(());
        };
        let held = match crate::exec::reified::held_type(self.heap, v) {
            0 | UNPROVABLE => return exact(self.trust == Trust::Static),
            type_id if type_id == wanted => return Some(()),
            type_id => self.heap.type_desc(type_id),
        };
        exact(held.is_some_and(|held| crate::exec::subtype::is_subtype(&held, &expected)))
    }

    fn view(
        &self,
        at: HeapRef,
        desc: &'static TypeDesc,
        scope: Option<&Scope>,
        holds_its_contents: impl FnOnce() -> bool,
    ) -> Option<()> {
        let wanted = crate::exec::reified::identity(self.heap, desc, scope);
        if wanted == 0 {
            return exact(holds_its_contents());
        }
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
