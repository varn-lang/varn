use super::cells::CellSpace;
use super::obj::HeapObj;
use super::young::YoungGen;
use crate::profile::HotspotCounters;
use crate::value::VmValue;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use vn_types::ClassObj;
use vn_types::HeapRef;

#[derive(Clone, Copy, Default)]
pub struct GcTime {
    pub major_ns: u64,
    pub major_max_ns: u64,
    pub minor_ns: u64,
    pub minor_max_ns: u64,
}

impl GcTime {
    pub(crate) fn add_major(&mut self, took: std::time::Duration) {
        let ns = took.as_nanos() as u64;
        self.major_ns += ns;
        self.major_max_ns = self.major_max_ns.max(ns);
    }

    pub(crate) fn add_minor(&mut self, took: std::time::Duration) {
        let ns = took.as_nanos() as u64;
        self.minor_ns += ns;
        self.minor_max_ns = self.minor_max_ns.max(ns);
    }
}

pub struct HeapInner {
    pub gc_time: GcTime,
    pub jit_epoch: u64,
    pub(crate) type_answers: vn_types::type_answers::TypeAnswers,
    types: std::cell::RefCell<TypeTable>,
    pub intrinsic_classes: FxHashMap<String, Rc<ClassObj>>,
    pub(crate) kind_classes: [Option<Rc<ClassObj>>; vn_core::RuntimeKind::COUNT],
    pub gc_collections: u64,
    pub gc_total_freed: u64,
    pub gc_threshold: u64,
    pub(crate) nursery_bytes: u64,
    pub(crate) nursery_target: u64,
    pub(crate) nursery_scale_permille: u64,
    pub(crate) nursery_retained_floor: u64,
    pub(crate) stress_cells: Option<u64>,
    pub(crate) live_bytes_after_major: u64,
    pub(crate) recalibrate_threshold: bool,
    pub(crate) young: YoungGen,
    pub(crate) cells: CellSpace,
    pub(super) text_keys: super::text_keys::TextKeys,
    pub(crate) unobserved_rejections: Vec<(Rc<crate::task::TaskCell>, String)>,
    pub(super) bigint_interner: FxHashMap<num_bigint::BigInt, HeapRef>,
    pub(super) decimal_interner: FxHashMap<bigdecimal::BigDecimal, HeapRef>,
    pub(super) major_work: super::cells::MarkQueue,
    pub hotspot: Option<Rc<RefCell<HotspotCounters>>>,
    pub(super) identity_index: FxHashMap<usize, HeapRef>,
    pub(super) variants: FxHashMap<(u32, i32), &'static vn_types::value::VariantDef>,
    pub(crate) verify_gc: bool,
    pub(crate) verified_at_births: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Birth {
    pub(crate) type_id: u32,
    pub(crate) nested: bool,
}

type Births = Vec<(Vec<u64>, Birth)>;

#[derive(Clone, Copy, Default)]
struct Remembered {
    storage: Option<vn_core::ArrayStorage>,
    entries: [u32; 2],
    array: u32,
}

#[derive(Default)]
struct TypeTable {
    births: FxHashMap<Box<str>, Births>,
    by_spelling: FxHashMap<String, u32>,
    distinct: Vec<std::rc::Rc<vn_core::TypeDesc>>,
    remembered_elements: Vec<Remembered>,
    homes: FxHashMap<(Box<str>, Box<str>), u32>,
    identities: FxHashMap<*const vn_core::TypeDesc, u32>,
    spelled: FxHashMap<u32, &'static vn_core::TypeDesc>,
}

impl TypeTable {
    fn seeded() -> Self {
        let mut table = Self::default();
        for (at, kind) in vn_types::vm_value::NARROW_TYPES.into_iter().enumerate() {
            let id = table.intern(vn_core::TypeDesc::Num(kind));
            assert_eq!(
                id as usize,
                at + 1,
                "the narrow scalar types own the first type ids"
            );
        }
        table
    }

    fn elements_of(&mut self, container: &vn_core::TypeDesc) -> Remembered {
        let mut elements = Remembered::default();
        if let vn_core::TypeDesc::Map(key, element) = container {
            elements.entries = [self.remembered(key), self.remembered(element)];
        } else if let vn_core::TypeDesc::Set(element) = container {
            elements.entries = [self.remembered(element); 2];
        } else if let vn_core::TypeDesc::Array(element) = container {
            elements.array = self.remembered(element);
            elements.storage = element.element_storage();
        }
        elements
    }

    fn remembered(&mut self, element: &vn_core::TypeDesc) -> u32 {
        let element = if let vn_core::TypeDesc::Nullable(inner) = element {
            inner
        } else {
            element
        };
        if let vn_core::TypeDesc::Num(kind) = element {
            return vn_types::vm_value::NARROW_TYPES
                .iter()
                .position(|narrow| narrow == kind)
                .map_or(0, |at| at as u32 + 1);
        }
        if let vn_core::TypeDesc::Unique { .. } = element {
            return self.intern(element.clone());
        }
        0
    }

    fn intern(&mut self, desc: vn_core::TypeDesc) -> u32 {
        let spelling = desc.encode();
        if let Some(&id) = self.by_spelling.get(&spelling) {
            return id;
        }
        let at = match self.distinct.iter().position(|d| d.equivalent(&desc)) {
            Some(at) => at,
            None => {
                let elements = self.elements_of(&desc);
                self.remembered_elements.push(elements);
                self.distinct.push(std::rc::Rc::new(desc));
                self.distinct.len() - 1
            }
        };
        let id = at as u32 + 1;
        assert!(
            id < vn_types::vm_value::TOKEN_ELEMENT_LIMIT,
            "a type token has no room for this many types"
        );
        self.by_spelling.insert(spelling, id);
        id
    }
}

impl Drop for HeapInner {
    fn drop(&mut self) {
        vn_types::memory::ExternalLedger::detach();
        crate::clif_link::invalidate_epoch(self.jit_epoch);
    }
}

const STRESSED_RUNS: u64 = 8;

impl HeapInner {
    pub(crate) fn type_desc(&self, type_id: u32) -> Option<std::rc::Rc<vn_core::TypeDesc>> {
        let at = (type_id as usize).checked_sub(1)?;
        self.types.borrow().distinct.get(at).cloned()
    }

    #[inline]
    pub(crate) fn remembered_element(&self, container: u32, position: usize) -> u32 {
        self.remembered_in(container).entries[position.min(1)]
    }

    #[inline]
    fn remembered_in(&self, container: u32) -> Remembered {
        (container as usize)
            .checked_sub(1)
            .and_then(|at| self.types.borrow().remembered_elements.get(at).copied())
            .unwrap_or_default()
    }

    pub(crate) fn type_token(&self, type_id: u32) -> vn_types::VmValue {
        let held = self.remembered_in(type_id);
        vn_types::VmValue::type_token(type_id, held.array, held.storage)
    }

    pub(crate) fn class_home_id(&self, module: &str, name: &str) -> u32 {
        let home = (
            Box::from(vn_core::paths::portable_path(module).as_str()),
            Box::from(name),
        );
        *self
            .types
            .borrow_mut()
            .homes
            .entry(home)
            .or_insert_with(vn_types::value::reserve_class_id)
    }

    pub(crate) fn adopt_class_home(&self, class: &vn_types::ClassObj) {
        let home = (
            Box::from(class.module.as_ref()),
            Box::from(class.name.as_str()),
        );
        self.types.borrow_mut().homes.insert(home, class.id);
    }

    pub(crate) fn intern_type(&self, canonical: vn_core::TypeDesc) -> u32 {
        self.types.borrow_mut().intern(canonical)
    }

    #[inline]
    pub(crate) fn identity_of(&self, desc: &'static vn_core::TypeDesc) -> Option<u32> {
        let at = std::ptr::from_ref(desc);
        self.types.borrow().identities.get(&at).copied()
    }

    pub(crate) fn remember_identity(&self, desc: &'static vn_core::TypeDesc, type_id: u32) {
        let at = std::ptr::from_ref(desc);
        self.types.borrow_mut().identities.insert(at, type_id);
    }

    pub(crate) fn remember_spelling(&self, desc: &'static vn_core::TypeDesc, type_id: u32) {
        self.types.borrow_mut().spelled.insert(type_id, desc);
    }

    pub(crate) fn spelled_type(&self, type_id: u32) -> Option<&'static vn_core::TypeDesc> {
        self.types.borrow().spelled.get(&type_id).copied()
    }

    pub(crate) fn birth(&self, spelling: &str, context: &[vn_types::VmValue]) -> Option<Birth> {
        let types = self.types.borrow();
        let known = types.births.get(spelling)?;
        known
            .iter()
            .find(|(seen, _)| {
                seen.iter()
                    .copied()
                    .eq(context.iter().map(|w| w.raw_payload()))
            })
            .map(|(_, birth)| *birth)
    }

    pub(crate) fn remember_birth(
        &self,
        spelling: &str,
        context: &[vn_types::VmValue],
        birth: Birth,
    ) {
        let seen = context.iter().map(|w| w.raw_payload()).collect();
        let mut types = self.types.borrow_mut();
        types
            .births
            .entry(spelling.into())
            .or_default()
            .push((seen, birth));
    }

    #[inline(always)]
    pub(crate) fn type_id(&self, r: vn_types::HeapRef) -> u32 {
        self.cells.type_id(r)
    }

    #[inline(always)]
    pub(crate) fn set_type_id(&self, r: vn_types::HeapRef, type_id: u32) {
        self.cells.set_type_id(r, type_id);
        if let Some(HeapObj::Array(array)) = self.get(r) {
            let held = self.remembered_in(type_id);
            if let Some(storage) = held.storage {
                array.repack(storage);
            }
            if held.array != 0 {
                array.adopt_element(held.array);
            }
        }
    }

    pub(crate) fn new(settings: &crate::settings::ExecSettings) -> Self {
        let nursery_bytes = settings.nursery_bytes();
        let mut cells = CellSpace::default();
        cells.nursery_bytes = nursery_bytes;
        cells.run_cells = settings
            .stress_cells()
            .map(|cells| (cells / STRESSED_RUNS).max(1) as usize);
        cells.check_allocs = settings.gc_verify;
        Self {
            jit_epoch: crate::clif_link::next_epoch(),
            cells,
            intrinsic_classes: FxHashMap::default(),
            kind_classes: std::array::from_fn(|_| None),
            type_answers: Default::default(),
            text_keys: Default::default(),
            unobserved_rejections: Vec::new(),
            bigint_interner: FxHashMap::default(),
            decimal_interner: FxHashMap::default(),
            major_work: Default::default(),
            gc_collections: 0,
            gc_time: GcTime::default(),
            types: std::cell::RefCell::new(TypeTable::seeded()),
            gc_total_freed: 0,
            gc_threshold: Self::major_threshold(0, nursery_bytes),
            nursery_bytes,
            nursery_target: nursery_bytes,
            nursery_scale_permille: 1000,
            nursery_retained_floor: 0,
            stress_cells: settings.stress_cells(),
            live_bytes_after_major: 0,
            recalibrate_threshold: false,
            young: YoungGen::new(),
            hotspot: None,
            identity_index: FxHashMap::default(),
            variants: FxHashMap::default(),
            verify_gc: settings.gc_verify,
            verified_at_births: 0,
        }
    }

    #[inline]
    pub(super) fn identity_key(obj: &HeapObj) -> Option<usize> {
        match obj {
            HeapObj::Class(c) => Some(Rc::as_ptr(c) as usize),
            HeapObj::Generator(g) => Some(Rc::as_ptr(g) as usize),
            HeapObj::VmClosure(c) => Some(Rc::as_ptr(c) as usize),
            HeapObj::Str(..)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_) => None,
        }
    }

    #[inline(always)]
    pub(super) fn born_old(obj: &HeapObj) -> bool {
        matches!(
            obj,
            HeapObj::Class(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::NativeFn(..)
        )
    }

    #[inline(always)]
    pub fn is_int(&self, v: VmValue) -> bool {
        v.is_int()
    }

    #[inline(always)]
    pub fn as_int(&self, v: VmValue) -> i64 {
        v.int_or_zero()
    }

    #[inline(always)]
    pub fn to_f64_val(&self, v: VmValue) -> f64 {
        v.widened_f64()
    }

    pub(crate) fn set_intrinsic_class(&mut self, name: &str, cls: Rc<ClassObj>) {
        if let Some(kind) = vn_core::RuntimeKind::named(name) {
            self.kind_classes[kind as usize] = Some(cls.clone());
        }
        self.intrinsic_classes.insert(name.to_string(), cls);
    }

    pub(crate) fn kind_class(&self, kind: vn_core::RuntimeKind) -> Option<Rc<ClassObj>> {
        self.kind_classes[kind as usize].clone()
    }

    pub(crate) fn get_intrinsic_class(&self, name: &str) -> Option<Rc<ClassObj>> {
        self.intrinsic_classes.get(name).cloned()
    }

    pub(crate) fn objects_len(&self) -> usize {
        self.cells.capacity()
    }

    pub(crate) fn alloc_count(&self) -> u64 {
        self.young_births() + self.cells.old_births
    }
}

#[derive(Clone)]
pub struct Heap {
    pub(super) inner: Rc<std::cell::UnsafeCell<HeapInner>>,
}

impl Heap {
    pub(crate) fn new(settings: &crate::settings::ExecSettings) -> Self {
        let inner = Rc::new(std::cell::UnsafeCell::new(HeapInner::new(settings)));
        let limit = unsafe { std::ptr::addr_of_mut!((*inner.get()).young.limit) };
        vn_types::memory::ExternalLedger::attach(limit, settings.nursery_bytes());
        let heap = Self { inner };
        unsafe { (*heap.inner.get()).recompute_young_limit() };
        heap
    }

    #[inline(always)]
    pub(crate) fn jit_epoch(&self) -> u64 {
        unsafe { (*self.inner.get()).jit_epoch }
    }
}
impl std::ops::Deref for Heap {
    type Target = HeapInner;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        unsafe { &*self.inner.get() }
    }
}

impl std::ops::DerefMut for Heap {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *self.inner.get() }
    }
}

impl std::fmt::Debug for Heap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Heap {{ alloc_count: {} }}", self.alloc_count())
    }
}
