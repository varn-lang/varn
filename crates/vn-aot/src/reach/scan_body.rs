use super::{canonical, Definition, ModuleFacts, Solver, Tag};
use vn_core::OpCode;
use vn_types::bytecode::{decode, layout, Access, At, ConstKind, ImmKind, Operand};
use vn_types::chunk::{FunctionProto, Literal, PoolEntry};

pub(super) fn scan_body(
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

fn is_control_flow(op: OpCode) -> bool {
    matches!(
        op,
        OpCode::Jump | OpCode::JumpIfFalse | OpCode::JumpIfTrue | OpCode::Loop | OpCode::Try
    )
}
