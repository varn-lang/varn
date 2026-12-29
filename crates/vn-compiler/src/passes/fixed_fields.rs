use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::record_layout::record_slot;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::SsaOp;

use super::escape::same_cell;
use crate::ssa::ir::{Inst, SsaFunc, Terminator, Value};
use crate::ssa::verify::inst_uses;

enum Literal {
    Fields(Vec<(Arc<str>, Value)>),
    Elements(Vec<Value>),
}

enum Read {
    Held(Value),
    Length(usize),
}

#[derive(Default)]
struct Literals {
    ints: FxHashMap<Value, i64>,
    built: FxHashMap<Value, Literal>,
    aliases: FxHashMap<Value, Value>,
    remembered: FxHashMap<Value, Value>,
}

impl Literals {
    fn of(func: &SsaFunc) -> Self {
        let mut literals = Self::default();
        for inst in func.blocks.iter().flat_map(|block| &block.insts) {
            if let Some(dest) = inst.dest {
                literals.record(dest, &inst.kind);
            }
        }
        let mut escaped: FxHashSet<Value> = FxHashSet::default();
        for block in &func.blocks {
            for inst in &block.insts {
                if literals.read(inst).is_none() && !literals.is_alias(inst) {
                    escaped.extend(
                        inst_uses(&inst.kind)
                            .into_iter()
                            .filter_map(|used| literals.site(used)),
                    );
                }
            }
            escaped.extend(term_uses(&block.term).filter_map(|used| literals.site(used)));
        }
        for inst in func.blocks.iter().flat_map(|block| &block.insts) {
            if let (Some(dest), Some((site, Read::Held(value)))) = (inst.dest, literals.read(inst))
                && literals.held_like(func, value, dest).is_none()
            {
                escaped.insert(site);
            }
        }
        literals.built.retain(|site, _| !escaped.contains(site));
        literals
    }

    fn record(&mut self, dest: Value, kind: &SsaOp) {
        if let SsaOp::ConstInt(n) = kind {
            self.ints.insert(dest, *n);
        } else if let SsaOp::BuildObject { pairs } = kind {
            let names: FxHashSet<&Arc<str>> = pairs.iter().map(|(name, _)| name).collect();
            if names.len() == pairs.len() {
                self.built.insert(dest, Literal::Fields(pairs.clone()));
            }
        } else if let SsaOp::BuildTuple { elements } | SsaOp::BuildArray { elements, .. } = kind {
            self.built.insert(dest, Literal::Elements(elements.clone()));
        } else if let Some(cell) = same_cell(kind) {
            self.remembered.insert(dest, cell);
            if let Some(site) = self.site(cell) {
                self.aliases.insert(dest, site);
            }
        }
    }

    fn held_like(&self, func: &SsaFunc, value: Value, read: Value) -> Option<Value> {
        let wanted = func.value_ty(read);
        let boxed = |held: Value| func.slot_of(held) == SlotKind::Dynamic;
        let unboxed = |held: &Value| {
            let inner = self.remembered.get(held).copied();
            inner.filter(|_| boxed(*held))
        };
        std::iter::successors(Some(value), unboxed)
            .find(|held| func.value_ty(*held) == wanted)
            .or_else(|| (boxed(value) && boxed(read)).then_some(value))
    }

    fn site(&self, value: Value) -> Option<Value> {
        let site = self.aliases.get(&value).copied().unwrap_or(value);
        self.built.contains_key(&site).then_some(site)
    }

    fn is_alias(&self, inst: &Inst) -> bool {
        inst.dest
            .is_some_and(|dest| self.aliases.contains_key(&dest))
    }

    fn read(&self, inst: &Inst) -> Option<(Value, Read)> {
        inst.dest?;
        if let SsaOp::GetProperty { object, name } = &inst.kind {
            let site = self.site(*object)?;
            let Literal::Fields(pairs) = self.built.get(&site)? else {
                return None;
            };
            let (_, value) = pairs.iter().find(|(held, _)| held == name)?;
            return Some((site, Read::Held(*value)));
        }
        if let SsaOp::GetFixedField { object, slot, .. } = &inst.kind {
            let site = self.site(*object)?;
            let value = match self.built.get(&site)? {
                Literal::Fields(pairs) => pairs
                    .iter()
                    .find(|(name, _)| {
                        record_slot(name, pairs.iter().map(|(held, _)| held.as_ref()))
                            == usize::from(*slot)
                    })
                    .map(|(_, value)| *value)?,
                Literal::Elements(elements) => *elements.get(usize::from(*slot))?,
            };
            return Some((site, Read::Held(value)));
        }
        if let SsaOp::ArrayLength { operand } = &inst.kind {
            let site = self.site(*operand)?;
            let Literal::Elements(elements) = self.built.get(&site)? else {
                return None;
            };
            return Some((site, Read::Length(elements.len())));
        }
        if let SsaOp::GetIndex { object, index } | SsaOp::ArrayGetIndex { object, index } =
            &inst.kind
        {
            let site = self.site(*object)?;
            let Literal::Elements(elements) = self.built.get(&site)? else {
                return None;
            };
            let at = usize::try_from(*self.ints.get(index)?).ok()?;
            return Some((site, Read::Held(*elements.get(at)?)));
        }
        None
    }
}

fn term_uses(term: &Terminator) -> impl Iterator<Item = Value> {
    let mut uses = Vec::new();
    term.for_each_use(|value| uses.push(value));
    uses.into_iter()
}

pub fn run(func: &mut SsaFunc) -> bool {
    let literals = Literals::of(func);
    if literals.built.is_empty() {
        return false;
    }

    let mut forwards: FxHashMap<Value, Value> = FxHashMap::default();
    let mut blocks = std::mem::take(&mut func.blocks);
    for block in &mut blocks {
        block.insts.retain_mut(|inst| {
            let Some(dest) = inst.dest else {
                return true;
            };
            match literals.read(inst) {
                Some((_, Read::Length(len))) => {
                    inst.kind = SsaOp::ConstInt(len as i64);
                    true
                }
                Some((_, Read::Held(value))) => {
                    let operand = literals.held_like(func, value, dest).unwrap_or(value);
                    if func.value_ty(operand) == func.value_ty(dest) {
                        forwards.insert(dest, operand);
                        return false;
                    }
                    inst.kind = SsaOp::Cast { operand };
                    true
                }
                None => literals.site(dest).is_none(),
            }
        });
    }
    func.blocks = blocks;
    func.replace_uses_with_map(&forwards);
    true
}
