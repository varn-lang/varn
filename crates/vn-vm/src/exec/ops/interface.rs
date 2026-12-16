use crate::closure::VmClosure;
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use std::rc::Rc;
use vn_core::layout::MemberSlot;
use vn_core::MemberKey;
use vn_types::chunk::ICKind;
use vn_types::value::ClassObj;

#[derive(Clone, Copy)]
pub(crate) enum InterfaceMember {
    Instance(MemberSlot),
    Static(MemberSlot),
    Core(MemberKey),
}

fn core_member(selector: u32) -> Option<MemberKey> {
    MemberKey::ALL
        .into_iter()
        .find(|key| vn_core::layout::selector(key.name()) == selector)
}

pub(crate) fn locate(heap: &Heap, receiver: VmValue, selector: u32) -> Option<InterfaceMember> {
    let class = crate::exec::props::get_class(receiver, heap);
    locate_in(heap, receiver, class.as_ref(), selector)
}

fn record_member(heap: &Heap, receiver: VmValue, selector: u32) -> Option<InterfaceMember> {
    if !receiver.is_heap() {
        return None;
    }
    let Some(HeapObj::Object(obj)) = heap.get(receiver.as_heap()) else {
        return None;
    };
    obj.borrow()
        .shape()
        .fields()
        .find(|(name, _)| vn_core::layout::selector(name) == selector)
        .and_then(|(_, slot)| u16::try_from(slot).ok())
        .map(|slot| InterfaceMember::Instance(MemberSlot::Field(slot)))
}

fn locate_in(
    heap: &Heap,
    receiver: VmValue,
    class: Option<&Rc<ClassObj>>,
    selector: u32,
) -> Option<InterfaceMember> {
    let is_class_object =
        receiver.is_heap() && matches!(heap.get(receiver.as_heap()), Some(HeapObj::Class(_)));
    class
        .and_then(|class| {
            let layout = class.layout.borrow();
            if is_class_object {
                layout.static_member(selector).map(InterfaceMember::Static)
            } else {
                layout.member(selector).map(InterfaceMember::Instance)
            }
        })
        .or_else(|| {
            carries_core_members(heap, receiver)
                .then(|| core_member(selector).map(InterfaceMember::Core))
                .flatten()
        })
}

fn carries_core_members(heap: &Heap, receiver: VmValue) -> bool {
    if !receiver.is_heap() {
        return false;
    }
    match heap.get(receiver.as_heap()) {
        Some(
            HeapObj::Class(_)
            | HeapObj::VmClosure(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_),
        ) => true,
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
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
        | None => false,
    }
}

impl ExecCtx {
    pub(crate) fn interface_member(
        &mut self,
        receiver: VmValue,
        selector: u32,
    ) -> VmResult<InterfaceMember> {
        let instance_class = self.heap.instance_of(receiver).map(|inst| inst.class_id);
        if let Some(class_id) = instance_class
            && let Some(member) = self.member_cache.get(class_id, selector)
        {
            return Ok(member);
        }
        if let Some(member) = record_member(&self.heap, receiver, selector) {
            return Ok(member);
        }
        let class = crate::exec::props::get_class(receiver, &self.heap);
        let member = locate_in(&self.heap, receiver, class.as_ref(), selector);
        if let (Some(class_id), Some(member)) = (instance_class, member) {
            self.member_cache.insert(class_id, selector, member);
        }
        member.ok_or_else(|| {
            RuntimeError::new(format!(
                "{} has no member for interface selector {selector:08x}",
                class.map_or_else(
                    || "a value without a class".to_owned(),
                    |class| format!("class '{}'", class.name)
                )
            ))
        })
    }

    fn vtable_value(&self, receiver: VmValue, slot: u16) -> VmResult<VmValue> {
        let class = crate::exec::props::get_class(receiver, &self.heap)
            .ok_or_else(|| RuntimeError::new("interface access on a value without a class"))?;
        let vtable = class.vtable.borrow();
        vtable.get(slot as usize).copied().ok_or_else(|| {
            RuntimeError::new(format!(
                "interface slot {slot} is out of range for class '{}'",
                class.name
            ))
        })
    }

    fn static_value(&self, receiver: VmValue, slot: u16) -> VmResult<VmValue> {
        match self.heap.get(receiver.as_heap()) {
            Some(HeapObj::Class(class)) => class.static_at(slot as usize).ok_or_else(|| {
                RuntimeError::new(format!(
                    "static slot {slot} is out of range for class '{}'",
                    class.name
                ))
            }),
            _ => Err(RuntimeError::new("static interface access on a non-class")),
        }
    }

    fn call_accessor(&mut self, accessor: VmValue, args: &[VmValue]) -> VmResult<VmValue> {
        if let Some((f, _, mask)) = self.heap.native_of(accessor) {
            return self
                .invoke_native(f, mask, args)
                .map_err(RuntimeError::from);
        }
        self.invoke(accessor, args)
    }

    pub fn interface_get_at(
        &mut self,
        receiver: VmValue,
        selector: u32,
        cs: usize,
        closure: &VmClosure,
    ) -> VmResult<VmValue> {
        if let Some(inst) = self.heap.instance_of(receiver)
            && let Some(slot) = cached_instance_field(closure, cs, inst.class_id)
            && let Some(value) = inst.field_at(slot)
        {
            return Ok(value);
        }
        let member = self.interface_member(receiver, selector)?;
        self.remember_instance_field(receiver, member, cs, closure);
        self.read_member(receiver, member)
    }

    pub fn interface_set_at(
        &mut self,
        receiver: VmValue,
        selector: u32,
        value: VmValue,
        cs: usize,
        closure: &VmClosure,
    ) -> VmResult<()> {
        if let Some(inst) = self.heap.instance_of(receiver)
            && let Some(slot) = cached_instance_field(closure, cs, inst.class_id)
            && inst.set_field_at(slot, value)
        {
            self.heap.write_barrier(receiver.as_heap(), value);
            return Ok(());
        }
        let member = self.interface_member(receiver, selector)?;
        self.remember_instance_field(receiver, member, cs, closure);
        self.write_member(receiver, member, value)
    }

    fn remember_instance_field(
        &self,
        receiver: VmValue,
        member: InterfaceMember,
        cs: usize,
        closure: &VmClosure,
    ) {
        let InterfaceMember::Instance(MemberSlot::Field(slot)) = member else {
            return;
        };
        let Some(inst) = self.heap.instance_of(receiver) else {
            return;
        };
        let megamorphic = closure
            .feedback
            .borrow()
            .sites
            .get(cs)
            .is_some_and(|site| site.megamorphic);
        if cs >= closure.ic_cache_len() || megamorphic {
            return;
        }
        let (offset, access) = inst.field_placement(slot as usize).unwrap_or((0, 0));
        let entry = vn_types::chunk::CacheEntry {
            id: inst.class_id,
            slot,
            is_class: ICKind::INSTANCE_FIELD,
            vtable_ver: 0,
            class: None,
            offset,
            access,
        };
        closure.ic_cache.borrow_mut()[cs].find_or_insert(entry);
        closure.feedback.borrow_mut().observe(cs, inst.class_id);
    }

    pub fn interface_get(&mut self, receiver: VmValue, selector: u32) -> VmResult<VmValue> {
        let member = self.interface_member(receiver, selector)?;
        self.read_member(receiver, member)
    }

    fn read_member(&mut self, receiver: VmValue, member: InterfaceMember) -> VmResult<VmValue> {
        match member {
            InterfaceMember::Instance(MemberSlot::Field(slot)) => {
                crate::exec::props::get_fixed_field(receiver, slot as usize, &mut self.heap)
            }
            InterfaceMember::Instance(MemberSlot::Method(slot)) => {
                crate::exec::method_bind::slot_method_bound(receiver, slot as usize, &mut self.heap)
            }
            InterfaceMember::Instance(MemberSlot::Accessor {
                get: Some(slot), ..
            }) => {
                let getter = self.vtable_value(receiver, slot)?;
                self.call_accessor(getter, &[receiver])
            }
            InterfaceMember::Static(MemberSlot::Field(slot) | MemberSlot::Method(slot)) => {
                self.static_value(receiver, slot)
            }
            InterfaceMember::Static(MemberSlot::Accessor {
                get: Some(slot), ..
            }) => {
                let getter = self.static_value(receiver, slot)?;
                self.call_accessor(getter, &[receiver])
            }
            InterfaceMember::Core(key) => {
                crate::exec::props::get_property(receiver, key.name(), &mut self.heap)
            }
            InterfaceMember::Instance(MemberSlot::Accessor { get: None, .. })
            | InterfaceMember::Static(MemberSlot::Accessor { get: None, .. }) => Err(
                RuntimeError::new("interface member has no getter in this class"),
            ),
        }
    }

    pub fn interface_set(
        &mut self,
        receiver: VmValue,
        selector: u32,
        value: VmValue,
    ) -> VmResult<()> {
        let member = self.interface_member(receiver, selector)?;
        self.write_member(receiver, member, value)
    }

    fn write_member(
        &mut self,
        receiver: VmValue,
        member: InterfaceMember,
        value: VmValue,
    ) -> VmResult<()> {
        match member {
            InterfaceMember::Instance(MemberSlot::Field(slot)) => {
                crate::exec::props::set_fixed_field(receiver, slot as usize, value, &mut self.heap)
            }
            InterfaceMember::Instance(MemberSlot::Accessor {
                set: Some(slot), ..
            }) => {
                let setter = self.vtable_value(receiver, slot)?;
                self.call_accessor(setter, &[receiver, value]).map(drop)
            }
            InterfaceMember::Static(MemberSlot::Field(slot)) => {
                crate::exec::props::set_fixed_field(receiver, slot as usize, value, &mut self.heap)
            }
            InterfaceMember::Static(MemberSlot::Accessor {
                set: Some(slot), ..
            }) => {
                let setter = self.static_value(receiver, slot)?;
                self.call_accessor(setter, &[receiver, value]).map(drop)
            }
            InterfaceMember::Instance(
                MemberSlot::Accessor { set: None, .. } | MemberSlot::Method(_),
            )
            | InterfaceMember::Static(
                MemberSlot::Accessor { set: None, .. } | MemberSlot::Method(_),
            )
            | InterfaceMember::Core(_) => Err(RuntimeError::new(
                "interface member cannot be assigned in this value",
            )),
        }
    }
}

fn cached_instance_field(closure: &VmClosure, cs: usize, class_id: u32) -> Option<usize> {
    if cs >= closure.ic_cache_len() {
        return None;
    }
    let cache = unsafe { &*closure.ic_cache.as_ptr() };
    cache[cs]
        .entries
        .iter()
        .find(|entry| entry.id == class_id && entry.is_class == ICKind::INSTANCE_FIELD)
        .map(|entry| entry.slot as usize)
}

const MEMBER_CACHE_SIZE: usize = 512;

#[derive(Clone, Copy)]
struct CachedMember {
    class_id: u32,
    selector: u32,
    member: InterfaceMember,
}

pub(crate) struct MemberCache {
    entries: Box<[Option<CachedMember>]>,
}

impl MemberCache {
    pub(crate) fn new() -> Self {
        Self {
            entries: vec![None; MEMBER_CACHE_SIZE].into_boxed_slice(),
        }
    }

    fn index(class_id: u32, selector: u32) -> usize {
        (class_id.wrapping_mul(0x9E37_79B1) ^ selector) as usize % MEMBER_CACHE_SIZE
    }

    fn get(&self, class_id: u32, selector: u32) -> Option<InterfaceMember> {
        self.entries[Self::index(class_id, selector)]
            .filter(|entry| entry.class_id == class_id && entry.selector == selector)
            .map(|entry| entry.member)
    }

    fn insert(&mut self, class_id: u32, selector: u32, member: InterfaceMember) {
        self.entries[Self::index(class_id, selector)] = Some(CachedMember {
            class_id,
            selector,
            member,
        });
    }
}
