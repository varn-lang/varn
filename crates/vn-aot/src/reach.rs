use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};
use vn_core::OpCode;
use vn_types::bytecode::{decode, layout, Access, At, ConstKind, ImmKind, Operand};
use vn_types::chunk::{Literal, PoolEntry};
use vn_types::FunctionProto;

/// Identity of a function prototype by address. Every id points into the
/// `modules` map borrowed by `analyze`, which is never mutated while the
/// solver runs, so every id stays valid (and unmoved, as `BTreeMap` nodes are
/// stable) for the whole analysis. Addresses are only compared, except in
/// `deref_proto`.
type ProtoId = *const FunctionProto;

/// The single dereference point for `ProtoId`. See the alias contract.
unsafe fn deref_proto<'a>(id: ProtoId) -> &'a FunctionProto {
    unsafe { &*id }
}

#[derive(Clone)]
enum Tag {
    Function(ProtoId),
    Class(usize),
    Global(u32),
    Module(String),
    Import(String, u32),
}

#[derive(Clone)]
enum Definition {
    Function(ProtoId),
    Class(usize),
    Alias(u32),
    Module(String),
    Import(String, u32),
}

#[derive(Default)]
struct ModuleFacts {
    opaque: bool,
    definitions: FxHashMap<u32, Vec<Definition>>,
    exports: FxHashMap<u32, Definition>,
    classes: Vec<Vec<ProtoId>>,
}

enum Demand {
    Global(String, u32),
    Slot(String, u32),
    Everything(String),
    Function(String, ProtoId),
}

pub(crate) struct Reachability {
    needed: FxHashSet<ProtoId>,
}

impl Reachability {
    pub(crate) fn needs(&self, proto: &FunctionProto) -> bool {
        self.needed.contains(&(proto as ProtoId))
    }
}

pub(crate) fn analyze(modules: &BTreeMap<String, FunctionProto>) -> Reachability {
    let mut solver = Solver {
        modules,
        facts: FxHashMap::default(),
        needed: FxHashSet::default(),
        seen_globals: FxHashSet::default(),
        seen_slots: FxHashSet::default(),
        seen_everything: FxHashSet::default(),
        queue: VecDeque::new(),
        canonical: FxHashMap::default(),
        unresolved: false,
    };
    for key in modules.keys() {
        solver.canonical.insert(
            vn_core::ModuleId::from_canonical_str(key).as_str(),
            key.clone(),
        );
    }
    let mut escapes = Vec::new();
    for (key, body) in modules {
        let facts = scan_body(key, body, &solver, &mut escapes);
        solver.facts.insert(key.clone(), facts);
    }
    for (key, tag) in escapes {
        solver.escape(&key, &tag);
    }
    solver.run();
    Reachability {
        needed: if solver.unresolved {
            solver.everything_needed()
        } else {
            solver.needed
        },
    }
}

struct Solver<'a> {
    modules: &'a BTreeMap<String, FunctionProto>,
    facts: FxHashMap<String, ModuleFacts>,
    needed: FxHashSet<ProtoId>,
    seen_globals: FxHashSet<(String, u32)>,
    seen_slots: FxHashSet<(String, u32)>,
    seen_everything: FxHashSet<String>,
    queue: VecDeque<Demand>,
    canonical: FxHashMap<String, String>,
    unresolved: bool,
}

impl Solver<'_> {
    fn demand_global(&mut self, module: &str, global: u32) {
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

    fn demand_slot(&mut self, module: &str, slot: u32) {
        let Some(module) = self.resolve(module) else {
            return;
        };
        let module = module.as_str();
        if self.seen_slots.insert((module.to_owned(), slot)) {
            self.queue.push_back(Demand::Slot(module.to_owned(), slot));
        }
    }

    fn demand_everything(&mut self, module: &str) {
        let Some(module) = self.resolve(module) else {
            return;
        };
        let module = module.as_str();
        if self.seen_everything.insert(module.to_owned()) {
            self.queue.push_back(Demand::Everything(module.to_owned()));
        }
    }

    fn demand_function(&mut self, module: &str, proto: ProtoId) {
        if self.needed.insert(proto) {
            self.queue
                .push_back(Demand::Function(module.to_owned(), proto));
        }
    }

    fn run(&mut self) {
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

    fn scan_function(&mut self, module: &str, proto: &FunctionProto) {
        let code = &proto.chunk.code;
        let constants = &proto.chunk.constants;
        let mut offset = 0;
        while offset < code.len() {
            let Some(lay) = layout(code, offset, constants) else {
                offset += 1;
                continue;
            };
            let mut global = None;
            let mut function = None;
            let mut module_spec = None;
            for operand in &lay.operands {
                match *operand {
                    Operand::Imm { at, kind } => {
                        if kind == ImmKind::GlobalSlot {
                            global = Some(at.read(code, offset) as u32);
                        }
                    }
                    Operand::Const { word, kind } => {
                        let index = At::Word(word).read(code, offset) as usize;
                        if kind == ConstKind::Function {
                            function = Some(index);
                        } else if kind == ConstKind::Module {
                            module_spec = Some(index);
                        }
                    }
                    Operand::Reg { .. }
                    | Operand::Run { .. }
                    | Operand::Fixed { .. }
                    | Operand::Jump { .. } => {}
                }
            }
            if let Some(g) = global
                && matches!(lay.op, OpCode::LoadGlobalIdx)
            {
                self.demand_global(module, g);
            }
            if matches!(
                lay.op,
                OpCode::LoadGlobal | OpCode::StoreGlobal | OpCode::DefineGlobal
            ) {
                self.demand_everything(module);
            }
            if let Some(k) = function
                && let Some(PoolEntry::Function(child)) = constants.get(k)
            {
                self.demand_function(module, std::rc::Rc::as_ptr(child));
            }
            if let Some(k) = module_spec
                && let Some(PoolEntry::Literal(Literal::Str(spec))) = constants.get(k)
            {
                let spec: &str = spec;
                self.demand_everything(&canonical(spec, &proto.chunk.source_file));
            }
            offset += lay.len;
        }
    }
}

fn canonical(spec: &str, source_file: &str) -> String {
    vn_vm::exec::modules::resolve_specifier_from_path(spec, source_file)
        .map(|id| id.as_str())
        .unwrap_or_else(|_| spec.to_owned())
}

fn scan_body(
    key: &str,
    body: &FunctionProto,
    solver: &Solver<'_>,
    escapes: &mut Vec<(String, Tag)>,
) -> ModuleFacts {
    let mut facts = ModuleFacts::default();
    let code = &body.chunk.code;
    let constants = &body.chunk.constants;
    let mut tags: Vec<Option<Tag>> = vec![None; 256];
    let mut offset = 0;
    while offset < code.len() {
        let Some(lay) = layout(code, offset, constants) else {
            facts.opaque = true;
            return facts;
        };
        let op = lay.op;
        if is_control_flow(op)
            || lay
                .operands
                .iter()
                .any(|o| matches!(o, Operand::Jump { .. }))
        {
            facts.opaque = true;
            return facts;
        }
        let mut global = None;
        let mut slot = None;
        let mut function = None;
        let mut module_spec = None;
        let mut name = None;
        let mut regs: Vec<(u8, Access)> = Vec::new();
        for operand in &lay.operands {
            match *operand {
                Operand::Imm { at, kind } => {
                    if kind == ImmKind::GlobalSlot {
                        global = Some(at.read(code, offset) as u32);
                    } else if kind == ImmKind::ModuleSlot {
                        slot = Some(at.read(code, offset) as u32);
                    }
                }
                Operand::Const { word, kind } => {
                    let index = At::Word(word).read(code, offset) as usize;
                    if kind == ConstKind::Name {
                        name = Some(index);
                    } else if kind == ConstKind::Function {
                        function = Some(index);
                    } else if kind == ConstKind::Module {
                        module_spec = Some(index);
                    }
                }
                Operand::Reg { at, access } => regs.push((at.read(code, offset), access)),
                Operand::Run { .. } | Operand::Fixed { .. } | Operand::Jump { .. } => {}
            }
        }
        let info = decode(code, offset, constants);
        let uses: Vec<u8> = info.as_ref().map(|i| i.uses.clone()).unwrap_or_default();
        let def = info.as_ref().and_then(|i| i.def);
        let reg_of = |index: usize| regs.get(index).map(|(r, _)| *r);

        if matches!(
            op,
            OpCode::LoadGlobal | OpCode::StoreGlobal | OpCode::DefineGlobal
        ) {
            facts.opaque = true;
            return facts;
        }
        let mut consumed_ok: Vec<u8> = Vec::new();
        let mut new_tag: Option<(u8, Tag)> = None;
        if op == OpCode::LoadStaticFn {
            if let (Some(dest), Some(k)) = (reg_of(0), function)
                && let Some(PoolEntry::Function(child)) = constants.get(k)
            {
                new_tag = Some((dest, Tag::Function(std::rc::Rc::as_ptr(child))));
            }
        } else if op == OpCode::LoadGlobalIdx {
            if let (Some(dest), Some(g)) = (reg_of(0), global) {
                new_tag = Some((dest, Tag::Global(g)));
            }
        } else if op == OpCode::LoadModule {
            if let (Some(dest), Some(k)) = (reg_of(0), module_spec)
                && let Some(PoolEntry::Literal(Literal::Str(spec))) = constants.get(k)
            {
                let spec: &str = spec;
                new_tag = Some((dest, Tag::Module(canonical(spec, &body.chunk.source_file))));
            }
        } else if op == OpCode::LoadModuleSlot {
            if let (Some(dest), Some(src), Some(s)) = (reg_of(0), reg_of(1), slot)
                && let Some(Tag::Module(spec)) = &tags[src as usize]
            {
                consumed_ok.push(src);
                new_tag = Some((dest, Tag::Import(spec.clone(), s)));
            }
        } else if op == OpCode::GetProperty {
            if let (Some(dest), Some(src), Some(k)) = (reg_of(0), reg_of(1), name)
                && let Some(Tag::Module(spec)) = &tags[src as usize]
                && let Some(PoolEntry::Literal(Literal::Str(property))) = constants.get(k)
                && let Some(export) = solver.export_slot(spec, property)
            {
                consumed_ok.push(src);
                new_tag = Some((dest, Tag::Import(spec.clone(), export)));
            }
        } else if op == OpCode::MakeClass {
            if let Some(dest) = reg_of(0) {
                facts.classes.push(Vec::new());
                new_tag = Some((dest, Tag::Class(facts.classes.len() - 1)));
            }
        } else if op == OpCode::DefineGlobalIdx || op == OpCode::StoreGlobalIdx {
            if let (Some(src), Some(g)) = (reg_of(0), global)
                && let Some(tag) = &tags[src as usize]
            {
                let definition = match tag {
                    Tag::Function(p) => Definition::Function(*p),
                    Tag::Class(c) => Definition::Class(*c),
                    Tag::Global(h) => Definition::Alias(*h),
                    Tag::Module(spec) => Definition::Module(spec.clone()),
                    Tag::Import(spec, s) => Definition::Import(spec.clone(), *s),
                };
                facts.definitions.entry(g).or_default().push(definition);
                consumed_ok.push(src);
            }
        } else if op == OpCode::StoreModuleSlot {
            if let (Some(src), Some(s)) = (reg_of(0), slot)
                && let Some(tag) = &tags[src as usize]
            {
                let definition = match tag {
                    Tag::Function(p) => Definition::Function(*p),
                    Tag::Class(c) => Definition::Class(*c),
                    Tag::Global(h) => Definition::Alias(*h),
                    Tag::Module(spec) => Definition::Module(spec.clone()),
                    Tag::Import(spec, s2) => Definition::Import(spec.clone(), *s2),
                };
                facts.exports.insert(s, definition);
                consumed_ok.push(src);
            }
        } else if op == OpCode::Method
            || op == OpCode::DefineStatic
            || op == OpCode::DefineGetter
            || op == OpCode::DefineSetter
            || op == OpCode::DefineStaticGetter
            || op == OpCode::DefineStaticSetter
        {
            if let (Some(class), Some(func)) = (reg_of(0), reg_of(1))
                && let Some(Tag::Class(c)) = &tags[class as usize]
                && let Some(Tag::Function(p)) = &tags[func as usize]
            {
                facts.classes[*c].push(*p);
                consumed_ok.push(class);
                consumed_ok.push(func);
            }
        } else if (op == OpCode::DeclareLayout || op == OpCode::FreezeClass)
            && let Some(class) = reg_of(0)
            && matches!(&tags[class as usize], Some(Tag::Class(_)))
        {
            consumed_ok.push(class);
        }

        for &u in &uses {
            if consumed_ok.contains(&u) {
                continue;
            }
            if let Some(tag) = tags[u as usize].clone() {
                escapes.push((key.to_owned(), tag));
            }
        }
        if let Some(d) = def {
            tags[d as usize] = None;
        }
        if let Some((dest, tag)) = new_tag {
            tags[dest as usize] = Some(tag);
        }
        offset += lay.len;
    }
    facts
}

impl Solver<'_> {
    fn escape(&mut self, key: &str, tag: &Tag) {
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

    fn export_slot(&self, module: &str, property: &str) -> Option<u32> {
        let key = self.canonical.get(module)?;
        let body = self.modules.get(key)?;
        body.export_names
            .iter()
            .position(|name| &**name == property)
            .map(|index| index as u32)
    }

    fn everything_needed(&self) -> FxHashSet<ProtoId> {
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

fn is_control_flow(op: OpCode) -> bool {
    matches!(
        op,
        OpCode::Jump | OpCode::JumpIfFalse | OpCode::JumpIfTrue | OpCode::Loop | OpCode::Try
    )
}
