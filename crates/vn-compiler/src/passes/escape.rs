use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::runtime_ops::RuntimeOp;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::SsaOp;

use crate::ssa::ir::{Inst, SsaFunc, Terminator, Value};
use crate::ssa::verify::inst_uses;

struct Site {
    stores: FxHashMap<u16, Value>,
    store_block: usize,
}

struct Read {
    dest: Value,
    site: Value,
    slot: u16,
}

#[derive(Default)]
struct Cells {
    sites: FxHashMap<Value, Site>,
    aliases: FxHashMap<Value, Value>,
    escaped: FxHashSet<Value>,
    reads: Vec<Read>,
}

pub(super) fn same_cell(kind: &SsaOp) -> Option<Value> {
    if let SsaOp::Cast { operand } = kind {
        return Some(*operand);
    }
    if let SsaOp::CallNativeOp {
        object,
        args,
        op_id,
    } = kind
        && *op_id == RuntimeOp::Stamp.id()
        && args.len() == 1
    {
        return Some(*object);
    }
    None
}

impl Cells {
    fn site_of(&self, v: Value) -> Option<Value> {
        let site = self.aliases.get(&v).copied().unwrap_or(v);
        self.sites.contains_key(&site).then_some(site)
    }

    fn born(&mut self, block: usize, inst: &Inst) -> bool {
        let Some(dest) = inst.dest else {
            return false;
        };
        let stores = if let SsaOp::AllocInstance { .. } = &inst.kind {
            FxHashMap::default()
        } else if let SsaOp::NewVariant {
            shared, payload, ..
        } = &inst.kind
        {
            self.escaped.extend(payload);
            (*shared..).zip(payload.iter().copied()).collect()
        } else {
            return false;
        };
        self.sites.insert(
            dest,
            Site {
                stores,
                store_block: block,
            },
        );
        true
    }

    fn touches(&mut self, block: usize, inst: &Inst, read_here: &mut FxHashSet<Value>) -> bool {
        if let SsaOp::SetFixedField {
            object,
            value,
            slot,
            ..
        } = &inst.kind
            && let Some(at) = self.site_of(*object)
        {
            self.escaped.insert(*value);
            if let Some(site) = self.sites.get_mut(&at) {
                let in_order = site.store_block == block && !read_here.contains(&at);
                if !in_order || site.stores.insert(*slot, *value).is_some() {
                    self.escaped.insert(at);
                }
            }
            return true;
        }
        let Some(dest) = inst.dest else {
            return false;
        };
        if let SsaOp::GetFixedField { object, slot, .. } = &inst.kind
            && let Some(site) = self.site_of(*object)
        {
            read_here.insert(site);
            self.reads.push(Read {
                dest,
                site,
                slot: *slot,
            });
            return true;
        }
        if let Some(site) = same_cell(&inst.kind).and_then(|cell| self.site_of(cell)) {
            self.aliases.insert(dest, site);
            return true;
        }
        false
    }

    fn of(func: &SsaFunc) -> Self {
        let mut cells = Self::default();
        for (at, block) in func.blocks.iter().enumerate() {
            let mut read_here = FxHashSet::default();
            for inst in &block.insts {
                if !cells.born(at, inst) && !cells.touches(at, inst, &mut read_here) {
                    cells.escaped.extend(inst_uses(&inst.kind));
                }
            }
            match &block.term {
                Terminator::Return(Some(v)) | Terminator::Throw(v) => {
                    cells.escaped.insert(*v);
                }
                Terminator::Branch {
                    cond,
                    then_args,
                    else_args,
                    ..
                } => {
                    cells.escaped.insert(*cond);
                    cells.escaped.extend(then_args.iter().chain(else_args));
                }
                Terminator::Jump { args, .. } => cells.escaped.extend(args),
                Terminator::Return(None) | Terminator::Unreachable => {}
            }
        }
        for (alias, site) in &cells.aliases {
            if cells.escaped.contains(alias) {
                cells.escaped.insert(*site);
            }
        }
        let escaped = &cells.escaped;
        cells.sites.retain(|v, _| !escaped.contains(v));
        cells
    }

    fn stored(&self, read: &Read) -> Option<Value> {
        self.sites.get(&read.site)?.stores.get(&read.slot).copied()
    }

    fn keep_forwardable(&mut self, func: &SsaFunc) {
        for read in &self.reads {
            let forwards = self.stored(read).is_some_and(|stored| {
                let held = func.value_ty(read.dest);
                func.value_ty(stored) == held || func.slot_of_ty(held) == SlotKind::Dynamic
            });
            if !forwards {
                self.sites.remove(&read.site);
            }
        }
    }
}

pub fn run(func: &mut SsaFunc) -> bool {
    let mut cells = Cells::of(func);
    cells.keep_forwardable(func);
    if cells.sites.is_empty() {
        return false;
    }

    let mut to: FxHashMap<Value, Value> = FxHashMap::default();
    let mut widened: FxHashMap<Value, Value> = FxHashMap::default();
    for read in &cells.reads {
        let Some(stored) = cells.stored(read) else {
            continue;
        };
        if func.value_ty(stored) == func.value_ty(read.dest) {
            to.insert(read.dest, stored);
        } else {
            widened.insert(read.dest, stored);
        }
    }
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            if let Some(&operand) = inst.dest.as_ref().and_then(|dest| widened.get(dest)) {
                inst.kind = SsaOp::Cast { operand };
            }
        }
        block.insts.retain(|inst| {
            let cell = if let SsaOp::SetFixedField { object, .. }
            | SsaOp::GetFixedField { object, .. } = &inst.kind
            {
                Some(*object)
            } else {
                inst.dest
            };
            cell.and_then(|cell| cells.site_of(cell)).is_none()
        });
    }
    let keys: Vec<Value> = to.keys().copied().collect();
    for k in keys {
        let mut v = to[&k];
        while let Some(&w) = to.get(&v) {
            if w == v {
                break;
            }
            v = w;
        }
        to.insert(k, v);
    }
    for (dest, stored) in to {
        func.replace_all_uses(dest, stored);
    }
    true
}
