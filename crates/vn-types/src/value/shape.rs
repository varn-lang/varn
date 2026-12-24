use super::RuntimeString;
use rustc_hash::FxHashMap as HashMap;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

static NEXT_SHAPE_ID: AtomicU32 = AtomicU32::new(1);

pub struct Shape {
    pub id: u32,
    pub class: Option<Rc<crate::value::ClassObj>>,
    pub property_names: HashMap<RuntimeString, usize>,

    ordered: Vec<RuntimeString>,
    slots: Vec<usize>,
    positional: bool,

    json_prefixes: OnceCell<Vec<String>>,
    transitions: RefCell<HashMap<RuntimeString, Rc<Shape>>>,
}

pub const SHAPE_ID_OFF: usize = std::mem::offset_of!(Shape, id);

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shape")
            .field("id", &self.id)
            .field("class", &self.class.as_ref().map(|c| &c.name))
            .field("property_names", &self.property_names)
            .finish()
    }
}

impl Shape {
    fn build(
        class: Option<Rc<crate::value::ClassObj>>,
        ordered: Vec<RuntimeString>,
        property_names: HashMap<RuntimeString, usize>,
    ) -> Rc<Self> {
        let slots: Vec<usize> = ordered.iter().map(|name| property_names[name]).collect();
        let positional = slots
            .iter()
            .enumerate()
            .all(|(position, &slot)| position == slot);
        Rc::new(Shape {
            id: NEXT_SHAPE_ID.fetch_add(1, Ordering::Relaxed),
            class,
            property_names,
            ordered,
            slots,
            positional,
            json_prefixes: OnceCell::new(),
            transitions: RefCell::new(HashMap::default()),
        })
    }

    fn extended(&self, key: RuntimeString) -> Rc<Self> {
        let mut ordered = self.ordered.clone();
        ordered.push(Arc::clone(&key));
        let property_names = if self.class.is_none() {
            ordered
                .iter()
                .map(|name| {
                    let slot = vn_core::record_layout::record_slot(
                        name,
                        ordered.iter().map(AsRef::as_ref),
                    );
                    (Arc::clone(name), slot)
                })
                .collect()
        } else {
            let mut appended = self.property_names.clone();
            appended.insert(key, self.ordered.len());
            appended
        };
        Shape::build(self.class.clone(), ordered, property_names)
    }

    pub fn with_class(&self, class: Rc<crate::value::ClassObj>) -> Rc<Self> {
        Shape::build(
            Some(class),
            self.ordered.clone(),
            self.property_names.clone(),
        )
    }

    pub fn class_root(class: Option<Rc<crate::value::ClassObj>>) -> Rc<Self> {
        Shape::build(class, Vec::new(), HashMap::default())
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

    pub fn create_root() -> Rc<Self> {
        Shape::class_root(None)
    }

    pub fn transition(&self, key: RuntimeString) -> Rc<Shape> {
        let mut trans = self.transitions.borrow_mut();
        if let Some(child) = trans.get(&key) {
            return Rc::clone(child);
        }
        let child = self.extended(Arc::clone(&key));
        trans.insert(key, Rc::clone(&child));
        child
    }

    #[inline]
    pub fn transition_str(&self, key: &str) -> Rc<Shape> {
        if let Some(child) = self.transitions.borrow().get(key) {
            return Rc::clone(child);
        }
        self.transition(Arc::from(key))
    }
}

thread_local! {
    static ROOT_SHAPE: Rc<Shape> = Shape::create_root();
}

pub fn root_shape() -> Rc<Shape> {
    ROOT_SHAPE.with(Rc::clone)
}
