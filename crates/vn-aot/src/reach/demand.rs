use super::{deref_proto, Definition, Demand, ProtoId, Solver, Tag};
use rustc_hash::FxHashSet;
use vn_types::chunk::PoolEntry;
use vn_types::FunctionProto;

impl Solver<'_> {
    pub(super) fn run(&mut self) {
        let keys: Vec<String> = self.modules.keys().cloned().collect();
        for key in &keys {
            self.root_demands(key);
        }
        while let Some(demand) = self.queue.pop_front() {
            match demand {
                Demand::Global(module, global) => self.global(&module, global),
                Demand::Slot(module, slot) => self.slot(&module, slot),
                Demand::Everything(module) => self.everything(&module),
                Demand::Function(module, proto) => {
                    let proto = unsafe { deref_proto(proto) };
                    self.scan_function(&module, proto);
                }
            }
        }
    }

    fn root_demands(&mut self, key: &str) {
        let opaque = self.facts.get(key).is_some_and(|facts| facts.opaque);
        if !opaque {
            return;
        }
        let modules = self.modules;
        let body = &modules[key];
        self.demand_everything(key);
        self.scan_function(key, body);
    }

    pub(super) fn demand_global(&mut self, module: &str, global: u32) {
        if self.seen_globals.insert((module.to_owned(), global)) {
            self.queue
                .push_back(Demand::Global(module.to_owned(), global));
        }
    }

    fn resolve(&mut self, module: &str) -> Option<String> {
        if let Some(key) = self.canonical.get(module) {
            return Some(key.clone());
        }
        if !module.starts_with("runtime:") {
            self.unresolved = true;
        }
        None
    }

    pub(super) fn demand_slot(&mut self, module: &str, slot: u32) {
        let Some(module) = self.resolve(module) else {
            return;
        };
        let module = module.as_str();
        if self.seen_slots.insert((module.to_owned(), slot)) {
            self.queue.push_back(Demand::Slot(module.to_owned(), slot));
        }
    }

    pub(super) fn demand_everything(&mut self, module: &str) {
        let Some(module) = self.resolve(module) else {
            return;
        };
        let module = module.as_str();
        if self.seen_everything.insert(module.to_owned()) {
            self.queue.push_back(Demand::Everything(module.to_owned()));
        }
    }

    pub(super) fn demand_function(&mut self, module: &str, proto: ProtoId) {
        if self.needed.insert(proto) {
            self.queue
                .push_back(Demand::Function(module.to_owned(), proto));
        }
    }

    fn definition(&mut self, module: &str, definition: &Definition) {
        match definition {
            Definition::Function(proto) => self.demand_function(module, *proto),
            Definition::Class(class) => {
                let methods = self
                    .facts
                    .get(module)
                    .and_then(|f| f.classes.get(*class))
                    .cloned()
                    .unwrap_or_default();
                for proto in methods {
                    self.demand_function(module, proto);
                }
            }
            Definition::Alias(global) => self.demand_global(module, *global),
            Definition::Module(spec) => self.demand_everything(spec),
            Definition::Import(spec, slot) => self.demand_slot(spec, *slot),
        }
    }

    fn global(&mut self, module: &str, global: u32) {
        let definitions = self
            .facts
            .get(module)
            .and_then(|f| f.definitions.get(&global))
            .cloned()
            .unwrap_or_default();
        for definition in &definitions {
            self.definition(module, definition);
        }
    }

    fn slot(&mut self, module: &str, slot: u32) {
        let known = self.facts.contains_key(module);
        let export = self
            .facts
            .get(module)
            .and_then(|f| f.exports.get(&slot))
            .cloned();
        match export {
            Some(definition) => self.definition(module, &definition),
            None if known => self.demand_everything(module),
            None => {}
        }
    }

    fn everything(&mut self, module: &str) {
        let (slots, globals): (Vec<u32>, Vec<u32>) = match self.facts.get(module) {
            Some(facts) => (
                facts.exports.keys().copied().collect(),
                facts.definitions.keys().copied().collect(),
            ),
            None => return,
        };
        for slot in slots {
            self.demand_slot(module, slot);
        }
        for global in globals {
            self.demand_global(module, global);
        }
    }

    pub(super) fn escape(&mut self, key: &str, tag: &Tag) {
        match tag {
            Tag::Function(proto) => self.demand_function(key, *proto),
            Tag::Class(class) => {
                let methods = self
                    .facts
                    .get(key)
                    .and_then(|f| f.classes.get(*class))
                    .cloned()
                    .unwrap_or_default();
                for proto in methods {
                    self.demand_function(key, proto);
                }
            }
            Tag::Global(global) => self.demand_global(key, *global),
            Tag::Module(spec) => self.demand_everything(spec),
            Tag::Import(spec, slot) => self.demand_slot(spec, *slot),
        }
    }

    pub(super) fn export_slot(&self, module: &str, property: &str) -> Option<u32> {
        let key = self.canonical.get(module)?;
        let body = self.modules.get(key)?;
        body.export_names
            .iter()
            .position(|name| &**name == property)
            .map(|index| index as u32)
    }

    pub(super) fn everything_needed(&self) -> FxHashSet<ProtoId> {
        let mut all = FxHashSet::default();
        for body in self.modules.values() {
            collect_all(body, &mut all);
        }
        all
    }
}

fn collect_all(proto: &FunctionProto, out: &mut FxHashSet<ProtoId>) {
    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(child) = entry {
            out.insert(std::rc::Rc::as_ptr(child));
            collect_all(child, out);
        }
    }
}
