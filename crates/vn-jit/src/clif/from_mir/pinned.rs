use crate::clif::emit::cold_block;
use std::collections::{BTreeMap, BTreeSet};

use cranelift_codegen::ir::{Block, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::mir::MirProto;
use vn_types::ssa::{SsaOp, ValueId};
use vn_types::FunctionProto;

use super::{arrays, heap, Ctx};

pub(super) struct Pins {
    pub prefill: BTreeMap<usize, Vec<ValueId>>,
    pub bodies: BTreeMap<ValueId, BTreeSet<usize>>,
}

pub(super) fn compute(
    mir: &MirProto,
    preds: &[Vec<usize>],
    rpo_pos: &[usize],
    reached: &[bool],
) -> Pins {
    let mut def_block: BTreeMap<ValueId, usize> = BTreeMap::new();
    for (b, blk) in mir.blocks.iter().enumerate() {
        if !reached[b] {
            continue;
        }
        for inst in &blk.insts {
            if let Some(d) = inst.def() {
                def_block.insert(d, b);
            }
        }
    }
    let mut readers: BTreeMap<ValueId, Vec<usize>> = BTreeMap::new();
    for (b, blk) in mir.blocks.iter().enumerate() {
        if !reached[b] {
            continue;
        }
        for inst in &blk.insts {
            if let SsaOp::ArrayGetIndex { object, .. } = &inst.op {
                readers.entry(*object).or_default().push(b);
            }
        }
    }
    let mut headers: Vec<usize> = Vec::new();
    for h in 0..mir.blocks.len() {
        if !reached[h] {
            continue;
        }
        let body = super::cfg::loop_body(preds, rpo_pos, reached, h);
        if !body.is_empty() {
            headers.push(h);
        }
    }
    let mut bodies: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for h in &headers {
        let body = super::cfg::loop_body(preds, rpo_pos, reached, *h);
        bodies.insert(*h, body.into_iter().collect());
    }
    let mut best: BTreeMap<ValueId, (usize, usize, usize)> = BTreeMap::new();
    for (object, uses) in &readers {
        for h in &headers {
            let body = &bodies[h];
            if !uses.iter().all(|u| body.contains(u)) {
                continue;
            }
            let mut ok = true;
            for b in body.iter() {
                let blk = &mir.blocks[*b];
                if blk.params.contains(object) {
                    ok = false;
                    break;
                }
                for inst in &blk.insts {
                    if !super::view_invalidation::keeps_views(mir, &inst.op) {
                        ok = false;
                        break;
                    }
                    if let SsaOp::ArraySetIndex { object: o, .. }
                    | SsaOp::BytesSetIndex { object: o, .. }
                    | SsaOp::ArrayPush { array: o, .. } = &inst.op
                        && o == object
                    {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
            }
            if !ok {
                continue;
            }
            if def_block.get(object).is_some_and(|db| body.contains(db)) {
                continue;
            }
            let outside: Vec<usize> = preds[*h]
                .iter()
                .copied()
                .filter(|p| reached[*p] && !body.contains(p))
                .collect();
            if outside.len() != 1 {
                continue;
            }
            let pre = outside[0];
            let size = body.len();
            match best.get(object) {
                Some((_, s, _)) if *s >= size => {}
                Some(_) | None => {
                    best.insert(*object, (pre, size, *h));
                }
            }
        }
    }
    let mut prefill: BTreeMap<usize, Vec<ValueId>> = BTreeMap::new();
    let mut pinned_bodies: BTreeMap<ValueId, BTreeSet<usize>> = BTreeMap::new();
    for (object, (pre, _, header)) in best {
        prefill.entry(pre).or_default().push(object);
        pinned_bodies.insert(object, bodies[&header].clone());
    }
    for v in prefill.values_mut() {
        v.sort_unstable();
        v.dedup();
    }
    Pins {
        prefill,
        bodies: pinned_bodies,
    }
}

pub(super) fn trace_pins(proto: &FunctionProto, pins: &BTreeMap<usize, Vec<ValueId>>) {
    if !super::super::trace() || pins.is_empty() {
        return;
    }
    let flat: Vec<String> = pins
        .iter()
        .map(|(pre, objects)| format!("{pre}:{objects:?}"))
        .collect();
    eprintln!(
        "clif: pins {} [{}]",
        proto.name.as_deref().unwrap_or("<module>"),
        flat.join(" ")
    );
}

pub(super) fn refill(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
) -> Result<(), String> {
    let here = ctx.emitting_block.get();
    let objects: Vec<ValueId> = ctx
        .pinned_bodies
        .borrow()
        .iter()
        .filter(|(_, body)| body.contains(&here))
        .map(|(object, _)| *object)
        .collect();
    for object in objects {
        let Some(view) = ctx.views.of(object) else {
            continue;
        };
        let done = b.create_block();
        let obj = heap::boxed_value(b, ctx, values, object)?;
        let (data, len, disc) = arrays::resolve(b, ctx, obj, done);
        b.def_var(view.data, data);
        b.def_var(view.len, len);
        b.def_var(view.disc, disc);
        b.ins().jump(done, &[]);
        b.switch_to_block(done);
    }
    Ok(())
}

pub(super) fn prefill(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    objects: &[ValueId],
) -> Result<Block, String> {
    let done = b.create_block();
    let mut slows = Vec::with_capacity(objects.len());
    for object in objects {
        let slow = cold_block(b);
        slows.push(slow);
        let _ = arrays::view(b, ctx, values, *object, slow)?;
    }
    b.ins().jump(done, &[]);
    for slow in slows {
        b.switch_to_block(slow);
        b.ins().jump(done, &[]);
    }
    b.switch_to_block(done);
    Ok(done)
}
