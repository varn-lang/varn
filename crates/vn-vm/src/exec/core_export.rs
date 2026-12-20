use crate::error::{RuntimeError, VmResult};
use crate::exec::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_types::value::EnumVariantData;
use vn_types::ClassObj;

#[derive(Default)]
pub(crate) struct CoreCache {
    classes: rustc_hash::FxHashMap<(&'static str, &'static str), std::rc::Rc<ClassObj>>,
    pub(crate) step: Option<StepVariants>,
}

#[derive(Clone)]
pub(crate) struct StepVariants {
    pub(crate) done: VmValue,
    pub(crate) item: std::rc::Rc<EnumVariantData>,
}

impl ExecCtx {
    pub(crate) fn core_class(
        &mut self,
        module: &'static str,
        name: &'static str,
        held: Option<VmValue>,
    ) -> VmResult<std::rc::Rc<ClassObj>> {
        if let Some(class) = self.core_cache.classes.get(&(module, name)) {
            return Ok(class.clone());
        }
        let value = self.core_export(module, name, held)?;
        let Some(HeapObj::Class(class)) = self.heap.get(value.as_heap()) else {
            return Err(RuntimeError::new(format!("'{name}' is not a class")));
        };
        let class = class.clone();
        self.core_cache
            .classes
            .insert((module, name), class.clone());
        Ok(class)
    }

    fn core_export(
        &mut self,
        module: &str,
        name: &str,
        held: Option<VmValue>,
    ) -> VmResult<VmValue> {
        let held = held.filter(|value| value.is_heap());
        let scope = self.heap.cells.pin(held.map(|value| value.as_heap()));
        let loaded = self.load_module(module);
        self.heap.cells.exit_native(scope);
        let loaded = loaded?;
        match self.heap.get(loaded.as_heap()) {
            Some(HeapObj::Module(exports)) => exports
                .export_map
                .get(name)
                .and_then(|&slot| exports.exports.get(slot))
                .copied(),
            _ => None,
        }
        .ok_or_else(|| RuntimeError::new(format!("'{name}' is not exported by {module}")))
    }
}
