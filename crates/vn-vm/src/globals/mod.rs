use crate::heap::Heap;
use crate::value::VmValue;
use rustc_hash::FxHashMap;
use std::cell::UnsafeCell;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ModuleGlobals {
    pub slots: *mut VmValue,
    len: u32,
}

impl ModuleGlobals {
    pub(crate) const NONE: Self = Self {
        slots: std::ptr::null_mut(),
        len: 0,
    };

    #[inline(always)]
    pub fn get(self, slot: u32) -> Option<VmValue> {
        (slot < self.len).then(|| unsafe { *self.slots.add(slot as usize) })
    }

    #[inline(always)]
    pub fn read(self, slot: u32) -> VmValue {
        assert!(slot < self.len, "E_GLOBAL_OOB: get {slot} >= {}", self.len);
        unsafe { *self.slots.add(slot as usize) }
    }

    #[inline(always)]
    pub fn write(self, slot: u32, value: VmValue) {
        assert!(slot < self.len, "E_GLOBAL_OOB: set {slot} >= {}", self.len);
        unsafe { *self.slots.add(slot as usize) = value };
    }
}

#[repr(C)]
pub struct GlobalStore {
    pub values: Vec<VmValue>,
    names: FxHashMap<Arc<str>, usize>,
    pub idx_to_name: Vec<Arc<str>>,
    modules: Vec<Box<[UnsafeCell<VmValue>]>>,
}

impl GlobalStore {
    pub(crate) fn new() -> Self {
        Self {
            values: Vec::new(),
            names: FxHashMap::default(),
            idx_to_name: Vec::new(),
            modules: Vec::new(),
        }
    }

    pub(crate) fn with_native_layout(heap: &mut Heap) -> Self {
        let mut native_map = crate::native_provider::natives().register_globals(heap);
        let order = vn_core::abi::NATIVE_GLOBALS;

        let mut values = Vec::with_capacity(order.len());
        let mut names = FxHashMap::default();
        let mut idx_to_name: Vec<Arc<str>> = Vec::with_capacity(order.len());

        for global in order {
            let name = global.name;
            let rc_name: Arc<str> = Arc::from(name);
            let Some(val) = native_map.remove(name) else {
                panic!("native global '{name}' sin valor en builtins");
            };
            names.insert(rc_name.clone(), values.len());
            idx_to_name.push(rc_name);
            values.push(val);
        }

        let mut leftover: Vec<(Arc<str>, VmValue)> = native_map.into_iter().collect();
        leftover.sort_by(|(a, _), (b, _)| a.as_ref().cmp(b.as_ref()));
        for (name, val) in leftover {
            names.insert(name.clone(), values.len());
            idx_to_name.push(name);
            values.push(val);
        }

        Self {
            values,
            names,
            idx_to_name,
            modules: Vec::new(),
        }
    }

    pub(crate) fn reserve_module_region(&mut self, count: u32, is_main: bool) -> ModuleGlobals {
        let region: Box<[UnsafeCell<VmValue>]> = (0..count.max(1))
            .map(|_| UnsafeCell::new(VmValue::null()))
            .collect();
        let globals = ModuleGlobals {
            slots: region.as_ptr().cast_mut().cast(),
            len: count,
        };
        self.modules.push(region);
        let main_slot = vn_core::well_known::MAIN_SLOT;
        if main_slot < count {
            globals.write(main_slot, VmValue::from_bool(is_main));
        }
        globals
    }

    pub(crate) fn for_each(&self, mut visit: impl FnMut(VmValue)) {
        self.values.iter().for_each(|&value| visit(value));
        for region in &self.modules {
            region.iter().for_each(|slot| visit(unsafe { *slot.get() }));
        }
    }

    pub fn define(&mut self, name: &str, value: VmValue) -> usize {
        if let Some(&idx) = self.names.get(name) {
            self.values[idx] = value;
            return idx;
        }
        let idx = self.values.len();
        let rc_name: Arc<str> = Arc::from(name);
        self.idx_to_name.push(rc_name.clone());
        self.values.push(value);
        self.names.insert(rc_name, idx);
        idx
    }

    pub fn set_by_name(&mut self, name: &str, value: VmValue) -> bool {
        if let Some(&idx) = self.names.get(name) {
            self.values[idx] = value;
            return true;
        }
        false
    }

    pub fn get_by_name(&self, name: &str) -> Option<VmValue> {
        let idx = *self.names.get(name)?;
        Some(self.values[idx])
    }

    #[inline(always)]
    pub fn get_by_index_unchecked(&self, idx: usize) -> VmValue {
        assert!(
            idx < self.values.len(),
            "E_GLOBAL_OOB: get {idx} >= {}",
            self.values.len()
        );
        self.values[idx]
    }
}

impl Default for GlobalStore {
    fn default() -> Self {
        Self::new()
    }
}
