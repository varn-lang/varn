use super::RuntimeString;
use rustc_hash::FxHashMap as HashMap;
use std::cell::{OnceCell, RefCell};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

static NEXT_SHAPE_ID: AtomicU32 = AtomicU32::new(1);

pub struct Shape {
    pub id: u32,
    pub property_names: HashMap<RuntimeString, usize>,

    ordered: Vec<RuntimeString>,
    slots: Vec<usize>,
    positional: bool,

    json_prefixes: OnceCell<Vec<String>>,
    transitions: RefCell<HashMap<RuntimeString, ShapeRef>>,
}

/// A shape of this thread's transition tree. The tree owns every shape and
/// only the end of the thread frees it, so the reference is always valid.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ShapeRef(NonNull<Shape>);

impl ShapeRef {
    #[inline(always)]
    pub fn as_ptr(self) -> *const Shape {
        self.0.as_ptr()
    }
}

impl std::ops::Deref for ShapeRef {
    type Target = Shape;

    #[inline(always)]
    fn deref(&self) -> &Shape {
        unsafe { self.0.as_ref() }
    }
}

impl std::fmt::Debug for ShapeRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

struct RootShape(ShapeRef);

impl Drop for RootShape {
    fn drop(&mut self) {
        let mut pending = vec![self.0];
        while let Some(shape) = pending.pop() {
            let shape = unsafe { Box::from_raw(shape.0.as_ptr()) };
            pending.extend(shape.transitions.borrow().values().copied());
        }
    }
}

pub const SHAPE_ID_OFF: usize = std::mem::offset_of!(Shape, id);

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shape")
            .field("id", &self.id)
            .field("property_names", &self.property_names)
            .finish()
    }
}

impl Shape {
    fn build(
        ordered: Vec<RuntimeString>,
        property_names: HashMap<RuntimeString, usize>,
    ) -> ShapeRef {
        let slots: Vec<usize> = ordered.iter().map(|name| property_names[name]).collect();
        let positional = slots
            .iter()
            .enumerate()
            .all(|(position, &slot)| position == slot);
        ShapeRef(NonNull::from(Box::leak(Box::new(Shape {
            id: NEXT_SHAPE_ID.fetch_add(1, Ordering::Relaxed),
            property_names,
            ordered,
            slots,
            positional,
            json_prefixes: OnceCell::new(),
            transitions: RefCell::new(HashMap::default()),
        }))))
    }

    fn extended(&self, key: RuntimeString) -> ShapeRef {
        let mut ordered = self.ordered.clone();
        ordered.push(key);
        let property_names = ordered
            .iter()
            .map(|name| {
                let slot =
                    vn_core::record_layout::record_slot(name, ordered.iter().map(AsRef::as_ref));
                (Arc::clone(name), slot)
            })
            .collect();
        Shape::build(ordered, property_names)
    }

    #[inline]
    pub fn slot_at(&self, position: usize) -> usize {
        self.slots[position]
    }

    pub fn fields(&self) -> impl Iterator<Item = (&RuntimeString, usize)> + '_ {
        self.ordered.iter().zip(self.slots.iter().copied())
    }

    #[inline]
    pub fn in_slot_order<R>(
        &self,
        values: &[crate::VmValue],
        read: impl FnOnce(&[crate::VmValue]) -> R,
    ) -> R {
        const ON_STACK: usize = 16;
        if self.positional {
            return read(values);
        }
        let mut short = [crate::VmValue::null(); ON_STACK];
        let mut long = Vec::new();
        let placed = match short.get_mut(..values.len()) {
            Some(short) => short,
            None => {
                long.extend_from_slice(values);
                &mut long[..]
            }
        };
        for (&slot, &value) in self.slots.iter().zip(values) {
            placed[slot] = value;
        }
        read(placed)
    }

    #[inline]
    pub fn ordered_names(&self) -> &[RuntimeString] {
        &self.ordered
    }

    pub fn json_prefixes(&self) -> &[String] {
        self.json_prefixes.get_or_init(|| {
            let ordered = &self.ordered;
            let mut json_prefixes = Vec::with_capacity(ordered.len());
            for (i, name) in ordered.iter().enumerate() {
                let mut p = String::new();
                if i > 0 {
                    p.push(',');
                }
                vn_core::text_repr::write_quoted_str(name, &mut p);
                p.push(':');
                json_prefixes.push(p);
            }
            json_prefixes
        })
    }

    pub fn transition(&self, key: RuntimeString) -> ShapeRef {
        *self
            .transitions
            .borrow_mut()
            .entry(key)
            .or_insert_with_key(|key| self.extended(Arc::clone(key)))
    }

    #[inline]
    pub fn transition_str(&self, key: &str) -> ShapeRef {
        if let Some(child) = self.transitions.borrow().get(key) {
            return *child;
        }
        self.transition(Arc::from(key))
    }
}

thread_local! {
    static ROOT_SHAPE: RootShape = RootShape(Shape::build(Vec::new(), HashMap::default()));
}

pub fn root_shape() -> ShapeRef {
    ROOT_SHAPE.with(|root| root.0)
}
