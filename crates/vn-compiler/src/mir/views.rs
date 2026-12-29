use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use vn_core::ArrayStorage;
use vn_types::mir::{MirInst, MirOp, MirProto, MirTy, MirValue, RefShape, TextRead, ViewKind};
use vn_types::ssa::{SsaOp, SsaTerm, ValueId};

mod loops;

use loops::Loops;

pub(crate) fn place_views(mir: &mut MirProto) -> Result<(), crate::OptError> {
    let loops = Loops::find(mir)?;
    let mut defined_in = definition_blocks(mir);
    hoist_invariants(mir, &loops, &mut defined_in);
    let mut placed: FxHashMap<(usize, ValueId, ViewKind), ValueId> = FxHashMap::default();
    let mut repairs: BTreeMap<usize, Vec<(ValueId, ValueId)>> = BTreeMap::new();
    let mut appended: Vec<(usize, MirInst)> = Vec::new();
    for block in 0..mir.blocks.len() {
        let insts = std::mem::take(&mut mir.blocks[block].insts);
        let mut available: FxHashMap<(ValueId, ViewKind), ValueId> = FxHashMap::default();
        let mut out = Vec::with_capacity(insts.len());
        for mut inst in insts {
            if let Some((array, kind)) = access(mir, &inst) {
                let home = loops.home_for(block, defined_in[array.0 as usize], kind);
                let view = match home {
                    Some(home) => {
                        *placed
                            .entry((home.preheader, array, kind))
                            .or_insert_with(|| {
                                let view = new_view(mir, kind);
                                appended
                                    .push((home.preheader, view_inst(view, array, kind, &inst)));
                                for &block in home.repaired_in {
                                    repairs.entry(block).or_default().push((view, array));
                                }
                                view
                            })
                    }
                    None => *available.entry((array, kind)).or_insert_with(|| {
                        let view = new_view(mir, kind);
                        out.push(view_inst(view, array, kind, &inst));
                        view
                    }),
                };
                inst.op = decomposed(&inst.op, view);
            }
            if !mir.keeps_views(&inst.op) {
                available.retain(|(_, kind), _| *kind == ViewKind::Text);
            }
            out.push(inst);
        }
        mir.blocks[block].insts = out;
    }
    for (block, inst) in appended {
        mir.blocks[block].insts.push(inst);
    }
    for (block, mut views) in repairs {
        views.sort_unstable();
        repair_views(mir, block, &views);
    }
    Ok(())
}

fn repair_views(mir: &mut MirProto, block: usize, views: &[(ValueId, ValueId)]) {
    let insts = std::mem::take(&mut mir.blocks[block].insts);
    let mut out = Vec::with_capacity(insts.len() + views.len());
    for inst in insts {
        let refreshes = !mir.keeps_views(&inst.op);
        let (line, ip) = (inst.line, inst.ip);
        out.push(inst);
        if refreshes {
            out.extend(views.iter().map(|&(view, array)| MirInst {
                dest: None,
                op: MirOp::RefreshView { view, array },
                line,
                ip,
                cache: None,
                resume: None,
            }));
        }
    }
    mir.blocks[block].insts = out;
}

fn access(mir: &MirProto, inst: &MirInst) -> Option<(ValueId, ViewKind)> {
    let op = inst.op.source()?;
    let integer = |index: ValueId| mir.value_ty(index) == vn_types::register_meta::SlotKind::Int;
    if let SsaOp::ArrayGetIndex { object, index } = op {
        let storage = match inst.dest {
            Some(dest) if !is_tuple(mir, *object) => mir.elem_storage(dest),
            Some(_) | None => ArrayStorage::Boxed,
        };
        integer(*index).then_some((*object, ViewKind::Array(storage)))
    } else if let SsaOp::ArraySetIndex {
        object,
        index,
        value,
    } = op
    {
        let storage = mir.elem_storage(*value);
        (integer(*index) && storage.stores_without_barrier())
            .then_some((*object, ViewKind::Array(storage)))
    } else if let SsaOp::BytesGetIndex { object, index } = op {
        integer(*index).then_some((*object, ViewKind::Bytes))
    } else if let SsaOp::BytesSetIndex {
        object,
        index,
        value,
    } = op
    {
        let byte = mir.value_ty(*value) == vn_types::register_meta::SlotKind::Int;
        (integer(*index) && byte).then_some((*object, ViewKind::Bytes))
    } else if let SsaOp::CallNativeOp {
        object,
        args,
        op_id,
    } = op
    {
        let [index] = args[..] else {
            return None;
        };
        let is_text = mir.value_ty(*object) == vn_types::register_meta::SlotKind::Str;
        (TextRead::of_native(*op_id).is_some() && is_text && integer(index))
            .then_some((*object, ViewKind::Text))
    } else {
        None
    }
}

fn is_tuple(mir: &MirProto, object: ValueId) -> bool {
    matches!(
        mir.values[object.0 as usize].ty,
        MirTy::Ref {
            shape: RefShape::Tuple,
            ..
        }
    )
}

fn decomposed(op: &MirOp, view: ValueId) -> MirOp {
    match op.source() {
        Some(SsaOp::ArrayGetIndex { object, index } | SsaOp::BytesGetIndex { object, index }) => {
            MirOp::ElementLoad {
                view,
                array: *object,
                index: *index,
                checked: true,
            }
        }
        Some(
            SsaOp::ArraySetIndex {
                object,
                index,
                value,
            }
            | SsaOp::BytesSetIndex {
                object,
                index,
                value,
            },
        ) => MirOp::ElementStore {
            view,
            array: *object,
            index: *index,
            value: *value,
            checked: true,
        },
        Some(SsaOp::CallNativeOp {
            object,
            args,
            op_id,
        }) => match (TextRead::of_native(*op_id), &args[..]) {
            (Some(read), [index]) => MirOp::TextLoad {
                view,
                text: *object,
                index: *index,
                read,
            },
            (Some(_) | None, _) => op.clone(),
        },
        Some(_) | None => op.clone(),
    }
}

fn new_view(mir: &mut MirProto, kind: ViewKind) -> ValueId {
    let view = ValueId(mir.values.len() as u32);
    mir.values.push(MirValue {
        ty: MirTy::View(kind),
    });
    view
}

fn view_inst(view: ValueId, array: ValueId, kind: ViewKind, at: &MirInst) -> MirInst {
    MirInst {
        dest: Some(view),
        op: MirOp::ArrayView { array, kind },
        line: at.line,
        ip: at.ip,
        cache: None,
        resume: None,
    }
}

fn definition_blocks(mir: &MirProto) -> Vec<usize> {
    let mut blocks = vec![mir.entry.0 as usize; mir.values.len()];
    for (block, body) in mir.blocks.iter().enumerate() {
        let defs = body
            .params
            .iter()
            .copied()
            .chain(body.insts.iter().filter_map(MirInst::def));
        for value in defs {
            blocks[value.0 as usize] = block;
        }
    }
    blocks
}

fn hoist_invariants(mir: &mut MirProto, loops: &Loops, defined_in: &mut [usize]) {
    if loops.has_try() {
        return;
    }
    for block in 0..mir.blocks.len() {
        let insts = std::mem::take(&mut mir.blocks[block].insts);
        let mut kept = Vec::with_capacity(insts.len());
        for inst in insts {
            let target = inst
                .def()
                .zip(loops.hoist_target(mir, block, &inst, defined_in));
            match target {
                Some((dest, preheader)) => {
                    defined_in[dest.0 as usize] = preheader;
                    mir.hoisted.push(dest);
                    mir.blocks[preheader].insts.push(inst);
                }
                None => kept.push(inst),
            }
        }
        let moved = std::mem::replace(&mut mir.blocks[block].insts, kept);
        mir.blocks[block].insts.extend(moved);
    }
}

pub(super) fn jumps_to(term: &SsaTerm, header: usize) -> bool {
    matches!(term, SsaTerm::Jump { target, .. } if target.0 as usize == header)
}
