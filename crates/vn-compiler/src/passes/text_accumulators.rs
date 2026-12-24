use crate::ssa::ir::{BlockId, Inst, SsaFunc, Terminator, Value, ValueDef};
use crate::ssa::liveness::{protecting_handlers, Liveness};
use crate::ssa::verify::{inst_uses, out_edges};
use rustc_hash::{FxHashMap, FxHashSet};
use vn_tir::BackendTy;
use vn_types::ssa::{SsaBinOp, SsaOp, SsaUnOp};
use vn_types::vm_value::SSO_MAX_LEN;

type Group = FxHashSet<Value>;
type Owned = FxHashMap<Value, usize>;

pub fn run(func: &mut SsaFunc) {
    let flows = Flows::of(func);
    let groups = flows.groups();
    if groups.is_empty() {
        return;
    }
    let holders = Holders::of(func);
    let owned: Owned = groups
        .into_iter()
        .filter(|group| holders.single(group))
        .enumerate()
        .flat_map(|(id, group)| group.into_iter().map(move |v| (v, id)))
        .collect();
    if owned.is_empty() {
        return;
    }
    own_incoming_texts(func, &owned);
    append_in_place(func, &owned);
}

fn joined_parts(kind: &SsaOp) -> Option<(Value, Vec<Value>)> {
    if let SsaOp::Binary {
        op: SsaBinOp::StrConcat,
        lhs,
        rhs,
    } = kind
    {
        return Some((*lhs, vec![*rhs]));
    }
    if let SsaOp::BuildStr { parts } = kind
        && let [first, rest @ ..] = parts.as_slice()
        && !rest.is_empty()
    {
        return Some((*first, rest.to_vec()));
    }
    None
}

struct Flows {
    joins: Vec<Value>,
    next: FxHashMap<Value, Vec<Value>>,
    previous: FxHashMap<Value, Vec<Value>>,
}

impl Flows {
    fn of(func: &SsaFunc) -> Flows {
        let mut joins = Vec::new();
        let mut edges = Vec::new();
        for block in &func.blocks {
            for inst in &block.insts {
                if let Some(dest) = inst.dest
                    && let Some((into, _)) = joined_parts(&inst.kind)
                {
                    joins.push(dest);
                    edges.push((into, dest));
                }
            }
            for (target, args) in out_edges(&block.term) {
                edges.extend(
                    args.iter()
                        .copied()
                        .zip(func.block(target).params.iter().copied())
                        .filter(|(_, param)| func.value_ty(*param) == BackendTy::Str),
                );
            }
        }
        let mut next: FxHashMap<Value, Vec<Value>> = FxHashMap::default();
        let mut previous: FxHashMap<Value, Vec<Value>> = FxHashMap::default();
        for (from, to) in edges {
            next.entry(from).or_default().push(to);
            previous.entry(to).or_default().push(from);
        }
        Flows {
            joins,
            next,
            previous,
        }
    }

    fn groups(&self) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for &join in &self.joins {
            if groups.iter().any(|group| group.contains(&join)) {
                continue;
            }
            let after = reached(join, &self.next);
            if !after.contains(&join) {
                continue;
            }
            let before = reached(join, &self.previous);
            groups.push(after.intersection(&before).copied().collect());
        }
        groups
    }
}

fn reached(from: Value, edges: &FxHashMap<Value, Vec<Value>>) -> Group {
    let mut seen = Group::default();
    let mut pending = vec![from];
    while let Some(value) = pending.pop() {
        for &next in edges.get(&value).into_iter().flatten() {
            if seen.insert(next) {
                pending.push(next);
            }
        }
    }
    seen
}

fn only_reads(kind: &SsaOp) -> bool {
    matches!(
        kind,
        SsaOp::StrLength { .. }
            | SsaOp::Binary {
                op: SsaBinOp::StrEq | SsaBinOp::StrNe,
                ..
            }
    )
}

struct Holders<'a> {
    func: &'a SsaFunc,
    live: Liveness,
    handlers: Vec<Vec<usize>>,
    next: Vec<Vec<usize>>,
    home: FxHashMap<Value, usize>,
}

impl<'a> Holders<'a> {
    fn of(func: &'a SsaFunc) -> Holders<'a> {
        let handlers = protecting_handlers(func);
        let next = func
            .blocks
            .iter()
            .zip(&handlers)
            .map(|(block, handlers)| {
                let mut next = handlers.clone();
                next.extend(
                    out_edges(&block.term)
                        .iter()
                        .map(|(target, _)| target.0 as usize),
                );
                next
            })
            .collect();
        let home = func
            .blocks
            .iter()
            .enumerate()
            .flat_map(|(b, block)| {
                let results = block.insts.iter().filter_map(|inst| inst.dest);
                results
                    .chain(block.params.iter().copied())
                    .map(move |v| (v, b))
            })
            .collect();
        Holders {
            func,
            live: Liveness::analyze(func),
            handlers,
            next,
            home,
        }
    }

    fn single(&self, group: &Group) -> bool {
        let handed_on = self.handed_on(group);
        self.func.blocks.iter().enumerate().all(|(b, block)| {
            block.insts.iter().enumerate().all(|(i, inst)| {
                only_reads(&inst.kind) || self.instruction_keeps_one(group, &handed_on, b, i, inst)
            }) && self.edges_keep_one(group, &handed_on, b)
        })
    }

    fn handed_on(&self, group: &Group) -> FxHashSet<(usize, Value)> {
        let mut handed_on = FxHashSet::default();
        for (b, block) in self.func.blocks.iter().enumerate() {
            for inst in &block.insts {
                if let Some(into) = appended_text(group, inst) {
                    handed_on.insert((b, into));
                }
            }
            for (target, args) in out_edges(&block.term) {
                let params = &self.func.block(target).params;
                let kept = args.iter().zip(params);
                handed_on.extend(
                    kept.filter(|(_, param)| group.contains(param))
                        .map(|(arg, _)| (b, *arg)),
                );
            }
        }
        handed_on
    }

    fn instruction_keeps_one(
        &self,
        group: &Group,
        handed_on: &FxHashSet<(usize, Value)>,
        b: usize,
        i: usize,
        inst: &Inst,
    ) -> bool {
        let uses = inst_uses(&inst.kind);
        let appended = appended_text(group, inst);
        if let Some(into) = appended {
            let named_once = uses.iter().filter(|v| **v == into).count() == 1;
            if !named_once || self.live.live_after(self.func, b, i).contains(&into) {
                return false;
            }
        }
        uses.iter()
            .filter(|v| group.contains(v) && appended != Some(**v))
            .all(|v| !self.is_handed_on_after(group, handed_on, *v, b, i))
    }

    fn is_handed_on_after(
        &self,
        group: &Group,
        handed_on: &FxHashSet<(usize, Value)>,
        v: Value,
        b: usize,
        i: usize,
    ) -> bool {
        let block = &self.func.blocks[b];
        let leaves = out_edges(&block.term).into_iter().any(|(target, args)| {
            let params = &self.func.block(target).params;
            args.iter()
                .zip(params)
                .any(|(arg, param)| *arg == v && group.contains(param))
        });
        let appended = block.insts[i + 1..]
            .iter()
            .any(|inst| appended_text(group, inst) == Some(v));
        if leaves || appended {
            return true;
        }
        self.reaches_hand_off(handed_on, v, self.next[b].clone())
    }

    fn reaches_hand_off(
        &self,
        handed_on: &FxHashSet<(usize, Value)>,
        v: Value,
        mut pending: Vec<usize>,
    ) -> bool {
        let home = self.home.get(&v).copied();
        let mut seen = FxHashSet::default();
        while let Some(at) = pending.pop() {
            if Some(at) == home || !seen.insert(at) {
                continue;
            }
            if handed_on.contains(&(at, v)) {
                return true;
            }
            pending.extend(&self.next[at]);
        }
        false
    }

    fn edges_keep_one(
        &self,
        group: &Group,
        handed_on: &FxHashSet<(usize, Value)>,
        b: usize,
    ) -> bool {
        out_edges(&self.func.blocks[b].term)
            .into_iter()
            .all(|(target, args)| {
                let params = &self.func.block(target).params;
                args.iter().zip(params).all(|(arg, param)| {
                    if !group.contains(arg) {
                        return true;
                    }
                    let passed_once = args.iter().filter(|other| *other == arg).count() == 1;
                    if !group.contains(param) {
                        let after = vec![target.0 as usize];
                        return passed_once && !self.reaches_hand_off(handed_on, *arg, after);
                    }
                    let still_read = self.handlers[b]
                        .iter()
                        .chain([&(target.0 as usize)])
                        .any(|&at| self.live.live_in[at].contains(&arg.0));
                    passed_once && !still_read
                })
            })
    }
}

fn appended_text(group: &Group, inst: &Inst) -> Option<Value> {
    inst.dest.filter(|dest| group.contains(dest))?;
    joined_parts(&inst.kind).map(|(into, _)| into)
}

fn new_text(func: &mut SsaFunc) -> Value {
    let value = Value(func.values.len() as u32);
    func.values.push(ValueDef { ty: BackendTy::Str });
    value
}

fn own_incoming_texts(func: &mut SsaFunc, owned: &Owned) {
    let short_literals: Group = func
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .filter(|inst| matches!(&inst.kind, SsaOp::ConstStr(text) if text.len() <= SSO_MAX_LEN))
        .filter_map(|inst| inst.dest)
        .collect();
    for b in 0..func.blocks.len() {
        let mut term = std::mem::replace(&mut func.blocks[b].term, Terminator::Unreachable);
        let (line, scope) = (func.blocks[b].term_line, func.blocks[b].term_scope);
        let edges: Vec<(BlockId, &mut Vec<Value>)> = match &mut term {
            Terminator::Jump { target, args } => vec![(*target, args)],
            Terminator::Branch {
                then_blk,
                then_args,
                else_blk,
                else_args,
                ..
            } => vec![(*then_blk, then_args), (*else_blk, else_args)],
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
        };
        for (target, args) in edges {
            for (at, arg) in args.iter_mut().enumerate() {
                let param = func.block(target).params[at];
                let group = owned.get(&param);
                if group.is_none() || group == owned.get(arg) || short_literals.contains(arg) {
                    continue;
                }
                let copy = new_text(func);
                func.blocks[b].insts.push(Inst {
                    dest: Some(copy),
                    kind: SsaOp::Unary {
                        op: SsaUnOp::StrOwn,
                        operand: *arg,
                    },
                    line,
                    scope,
                });
                *arg = copy;
            }
        }
        func.blocks[b].term = term;
    }
}

fn append_in_place(func: &mut SsaFunc, owned: &Owned) {
    for b in 0..func.blocks.len() {
        let insts = std::mem::take(&mut func.blocks[b].insts);
        let mut rewritten = Vec::with_capacity(insts.len());
        for inst in insts {
            let parts = joined_parts(&inst.kind);
            let (Some(dest), Some((mut into, rest))) =
                (inst.dest.filter(|dest| owned.contains_key(dest)), parts)
            else {
                rewritten.push(inst);
                continue;
            };
            let last = rest.len() - 1;
            for (at, piece) in rest.into_iter().enumerate() {
                let result = if at == last { dest } else { new_text(func) };
                rewritten.push(Inst {
                    dest: Some(result),
                    kind: SsaOp::Binary {
                        op: SsaBinOp::StrAppend,
                        lhs: into,
                        rhs: piece,
                    },
                    line: inst.line,
                    scope: inst.scope,
                });
                into = result;
            }
        }
        func.blocks[b].insts = rewritten;
    }
}
