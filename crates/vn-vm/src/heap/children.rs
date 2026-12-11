use super::cells::CellSpace;
use super::obj::HeapObj;
use crate::value::VmValue;
use rustc_hash::FxHashMap;
use std::rc::Rc;
use vn_types::HeapRef;

pub(crate) fn for_each_child(
    cells: &CellSpace,
    r: HeapRef,
    identity: &FxHashMap<usize, HeapRef>,
    minor: Option<u32>,
    f: &mut impl FnMut(HeapRef),
) {
    if cells.header_kind(r) == vn_types::cell::CELL_KIND_INSTANCE {
        // Same discriminator as `Heap::instance`: live instance-class cells
        // only ever hold initialized `InstanceData`.
        let inst = unsafe {
            vn_types::value::InstanceRef::from_data_ptr(
                (r.addr() as usize + vn_types::cell::INST_CELL_DATA_OFF) as *mut u8,
            )
        };
        let mut value = |v: VmValue| {
            if v.is_heap() {
                f(v.as_heap());
            }
        };
        inst.for_each_reference(&mut value);
        if minor.is_none()
            && let Some(cls) = vn_types::ClassObj::find_by_id(inst.class_id)
        {
            class_child(&cls, identity, &mut value);
        }
        return;
    }
    for_each_heap_child(cells.get(r), identity, minor, f)
}

fn for_each_heap_child(
    obj: &HeapObj,
    identity: &FxHashMap<usize, HeapRef>,
    minor: Option<u32>,
    f: &mut impl FnMut(HeapRef),
) {
    let mut value = |v: VmValue| {
        if v.is_heap() {
            f(v.as_heap());
        }
    };
    match obj {
        HeapObj::Str(_)
        | HeapObj::BigInt(_)
        | HeapObj::Decimal(_)
        | HeapObj::Range(_)
        | HeapObj::NativeFn(_, _, _)
        | HeapObj::FrozenModule(_)
        | HeapObj::Buffer(_) => {}
        HeapObj::Module(m) => m.exports.iter().for_each(|&v| value(v)),
        HeapObj::Array(arr) | HeapObj::Tuple(arr) => match arr.repr() {
            vn_types::ArrayRepr::Boxed(items) => items.iter().for_each(|&v| value(v)),
            vn_types::ArrayRepr::Ref(items) => {
                items.iter().for_each(|&r| value(VmValue::from_heap(r)))
            }
            vn_types::ArrayRepr::I64(_)
            | vn_types::ArrayRepr::F64(_)
            | vn_types::ArrayRepr::Char(_)
            | vn_types::ArrayRepr::Bool(_)
            | vn_types::ArrayRepr::I8(_)
            | vn_types::ArrayRepr::U8(_)
            | vn_types::ArrayRepr::I16(_)
            | vn_types::ArrayRepr::U16(_)
            | vn_types::ArrayRepr::I32(_)
            | vn_types::ArrayRepr::U32(_)
            | vn_types::ArrayRepr::F32(_)
            | vn_types::ArrayRepr::U64(_) => {}
        },
        HeapObj::Object(obj_ref) => {
            let guard = obj_ref.borrow();
            guard.for_each_field(|_, v| value(v));
            if minor.is_none()
                && let Some(cls) = guard.class()
            {
                class_child(&cls, identity, &mut value);
            }
        }
        HeapObj::VmClosure(clos) => {
            for upval in &clos.upvalues {
                value(upval.as_value());
            }
            clos.constants.iter().for_each(|&v| value(v));
        }
        HeapObj::Class(cls) => {
            cls.for_each_value_mut(&mut |v| value(*v));
            if minor.is_none()
                && let Some(parent) = cls.superclass.borrow().as_ref()
            {
                class_child(parent, identity, &mut value);
            }
        }
        HeapObj::Map(map_ref) => {
            for (k, v) in map_ref.read().iter() {
                value(k.0);
                value(*v);
            }
        }
        HeapObj::Set(set_ref) => set_ref.read().iter().for_each(|k| value(k.0)),
        HeapObj::BoundMethod(bm) => {
            value(bm.receiver);
            if let vn_types::value::BoundMethodTarget::Vm { closure, .. } = &bm.target {
                value(*closure);
            }
        }
        HeapObj::Spread(v) => value(*v),
        HeapObj::Upvalue(cell) => value(cell.value),
        HeapObj::EnumVariant(ev) => {
            for slot in &ev.slots {
                value(*slot);
            }
        }
        HeapObj::Task(task) => task.trace_values(&mut |v| value(v)),
        HeapObj::TaskHandle(cell) => cell.trace_cells(&mut |c| value(c.get())),
        HeapObj::Generator(generator) => generator.trace(&mut value),
    }
}

fn class_child(
    cls: &Rc<vn_types::ClassObj>,
    identity: &FxHashMap<usize, HeapRef>,
    value: &mut impl FnMut(VmValue),
) {
    if let Some(&idx) = identity.get(&(Rc::as_ptr(cls) as usize)) {
        value(VmValue::from_heap(idx));
    }
}
