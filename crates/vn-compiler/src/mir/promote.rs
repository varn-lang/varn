use std::collections::{BTreeMap, BTreeSet};

use vn_core::layout::{ScalarRepr, TypeLayout};
use vn_core::FieldAccess;
use vn_types::mir::{
    FieldStore, FlowGraph, MirBlock, MirEntryKind, MirInst, MirOp, MirProto, MirTy, MirValue,
    RefShape, Unwind,
};
use vn_types::ssa::{BlockId, SsaBinOp, SsaOp, SsaTerm, ValueId};

#[derive(Clone, Copy)]
struct Field {
    object: ValueId,
    slot: u16,
    offset: u32,
    access: FieldAccess,
    ty: MirTy,
    written: bool,
}

struct Loop {
    header: usize,
    body: usize,
    preheader: usize,
    exit: usize,
}

pub(crate) fn promote_fields(mir: &mut MirProto) {
    for header in 0..mir.blocks.len() {
        let graph = FlowGraph::of(mir);
        let Some(found) = shape(mir, &graph, header) else {
            continue;
        };
        if let Some(fields) = fields(mir, &found) {
            apply(mir, &found, &fields);
        }
    }
}

fn shape(mir: &MirProto, graph: &FlowGraph, header: usize) -> Option<Loop> {
    let members: BTreeSet<usize> = graph.loop_body(header).into_iter().collect();
    if members.len() != 2 || !members.contains(&header) {
        return None;
    }
    let body = members.into_iter().find(|&block| block != header)?;
    if !matches!(&mir.blocks[body].term, SsaTerm::Jump { target, .. } if target.0 as usize == header)
    {
        return None;
    }
    let SsaTerm::Branch {
        then_blk, else_blk, ..
    } = &mir.blocks[header].term
    else {
        return None;
    };
    let (then_blk, else_blk) = (then_blk.0 as usize, else_blk.0 as usize);
    let exit = match (then_blk == body, else_blk == body) {
        (true, false) => else_blk,
        (false, true) => then_blk,
        (true, true) | (false, false) => return None,
    };
    let mut entering = (0..mir.blocks.len())
        .filter(|&block| block != body && targets(&mir.blocks[block].term).contains(&header));
    let preheader = entering.next()?;
    let single = entering.next().is_none();
    let jumps = matches!(mir.blocks[preheader].term, SsaTerm::Jump { .. });
    (single && jumps).then_some(Loop {
        header,
        body,
        preheader,
        exit,
    })
}

fn fields(mir: &MirProto, found: &Loop) -> Option<Vec<Field>> {
    let blocks = [found.header, found.body];
    let inside: BTreeSet<ValueId> = blocks
        .iter()
        .flat_map(|&block| {
            let block = &mir.blocks[block];
            block
                .params
                .iter()
                .copied()
                .chain(block.insts.iter().filter_map(MirInst::def))
        })
        .collect();
    let mut fields: BTreeMap<u16, Field> = BTreeMap::new();
    for inst in blocks.iter().flat_map(|&block| &mir.blocks[block].insts) {
        if matches!(inst.op, MirOp::Forward { .. }) {
            continue;
        }
        let op = inst.op.source()?;
        let (object, slot, offset, access, accessed, written) = if let SsaOp::GetFixedField {
            object,
            slot,
            offset,
            access,
        } = op
        {
            (*object, *slot, *offset, *access, inst.def()?, false)
        } else if let SsaOp::SetFixedField {
            object,
            value,
            slot,
            offset,
            access,
        } = op
        {
            (*object, *slot, *offset, *access, *value, true)
        } else if register_only(op) {
            continue;
        } else {
            return None;
        };
        let ty = mir.values[accessed.0 as usize].ty;
        let instance = matches!(
            mir.values[object.0 as usize].ty,
            MirTy::Ref {
                shape: RefShape::Instance,
                nullable: false,
            }
        );
        if inside.contains(&object) || !instance || !scalar(access, ty) {
            return None;
        }
        let field = fields.entry(slot).or_insert(Field {
            object,
            slot,
            offset,
            access,
            ty,
            written: false,
        });
        if field.object != object || field.ty != ty {
            return None;
        }
        field.written |= written;
    }
    let fields: Vec<Field> = fields.into_values().collect();
    fields.iter().any(|field| field.written).then_some(fields)
}

fn scalar(access: FieldAccess, ty: MirTy) -> bool {
    let FieldAccess::Compact(kind) = access else {
        return false;
    };
    matches!(
        (ty.slot_kind(), TypeLayout::of_field(kind).repr),
        (vn_types::register_meta::SlotKind::Int, ScalarRepr::I64)
            | (vn_types::register_meta::SlotKind::Float, ScalarRepr::F64)
    )
}

fn register_only(op: &SsaOp) -> bool {
    if matches!(
        op,
        SsaOp::ConstInt(_) | SsaOp::ConstFloat(_) | SsaOp::ConstBool(_)
    ) {
        return true;
    }
    let SsaOp::Binary { op, .. } = op else {
        return false;
    };
    matches!(
        op,
        SsaBinOp::IntAdd
            | SsaBinOp::IntSub
            | SsaBinOp::IntMul
            | SsaBinOp::IntEq
            | SsaBinOp::IntNe
            | SsaBinOp::IntLt
            | SsaBinOp::IntLe
            | SsaBinOp::IntGt
            | SsaBinOp::IntGe
            | SsaBinOp::FloatAdd
            | SsaBinOp::FloatSub
            | SsaBinOp::FloatMul
            | SsaBinOp::FloatDiv
            | SsaBinOp::FloatLt
            | SsaBinOp::FloatLe
            | SsaBinOp::FloatGt
            | SsaBinOp::FloatGe
    )
}

fn apply(mir: &mut MirProto, found: &Loop, fields: &[Field]) {
    let (line, ip) = mir.blocks[found.header]
        .insts
        .first()
        .or_else(|| mir.blocks[found.body].insts.first())
        .map_or((0, 0), |inst| (inst.line, inst.ip));
    let site = |dest, op| MirInst {
        dest,
        op: MirOp::Source(op),
        line,
        ip,
        cache: None,
        resume: None,
    };
    let carried: Vec<ValueId> = fields.iter().map(|f| fresh(mir, f.ty, f.object)).collect();
    load_before(mir, found, fields, &carried, &site);

    let mut current = carried.clone();
    for block in [found.header, found.body] {
        let insts = std::mem::take(&mut mir.blocks[block].insts);
        let mut kept = Vec::with_capacity(insts.len());
        for mut inst in insts {
            let field = |slot: u16| fields.iter().position(|f| f.slot == slot);
            match inst.op.source() {
                Some(SsaOp::GetFixedField { slot, .. }) => {
                    if let Some(at) = field(*slot) {
                        inst.op = MirOp::Forward { value: current[at] };
                    }
                }
                Some(SsaOp::SetFixedField { slot, value, .. }) => {
                    if let Some(at) = field(*slot) {
                        current[at] = *value;
                        continue;
                    }
                }
                Some(SsaOp::Binary {
                    op: SsaBinOp::IntAdd | SsaBinOp::IntSub | SsaBinOp::IntMul,
                    ..
                }) => {
                    if let Some(at) = inst.def() {
                        mir.unwinds.push(Unwind {
                            at,
                            stores: stores(fields, &current),
                        });
                    }
                }
                Some(_) | None => {}
            }
            kept.push(inst);
        }
        mir.blocks[block].insts = kept;
        if block == found.header {
            store_after(mir, found, fields, &current, &site);
        }
    }
    if let SsaTerm::Jump { args, .. } = &mut mir.blocks[found.body].term {
        args.extend(current);
    }
    mir.blocks[found.header].params.extend(carried);
    mir.unwinds.sort_by_key(|unwind| unwind.at.0);
}

fn stores(fields: &[Field], current: &[ValueId]) -> Vec<FieldStore> {
    fields
        .iter()
        .zip(current)
        .filter(|(field, _)| field.written)
        .map(|(field, &value)| FieldStore {
            object: field.object,
            value,
            slot: field.slot,
            offset: field.offset,
            access: field.access,
        })
        .collect()
}

fn load_before(
    mir: &mut MirProto,
    found: &Loop,
    fields: &[Field],
    carried: &[ValueId],
    site: &impl Fn(Option<ValueId>, SsaOp) -> MirInst,
) {
    let guard = BlockId(mir.blocks.len() as u32);
    let header = BlockId(found.header as u32);
    let params: Vec<ValueId> = mir.blocks[found.header]
        .params
        .clone()
        .into_iter()
        .map(|p| fresh(mir, mir.values[p.0 as usize].ty, p))
        .collect();
    let mut insts = Vec::with_capacity(fields.len());
    let mut args = params.clone();
    for (field, &like) in fields.iter().zip(carried) {
        let loaded = fresh(mir, field.ty, like);
        insts.push(site(
            Some(loaded),
            SsaOp::GetFixedField {
                object: field.object,
                slot: field.slot,
                offset: field.offset,
                access: field.access,
            },
        ));
        args.push(loaded);
    }
    mir.blocks.push(MirBlock {
        cold: false,
        params,
        insts,
        term: SsaTerm::Jump {
            target: header,
            args,
        },
    });
    if let SsaTerm::Jump { target, .. } = &mut mir.blocks[found.preheader].term {
        *target = guard;
    }
    for entry in &mut mir.secondary_entries {
        if entry.block == header && matches!(entry.kind, MirEntryKind::Loop { .. }) {
            entry.block = guard;
        }
    }
}

fn store_after(
    mir: &mut MirProto,
    found: &Loop,
    fields: &[Field],
    current: &[ValueId],
    site: &impl Fn(Option<ValueId>, SsaOp) -> MirInst,
) {
    let landing = BlockId(mir.blocks.len() as u32);
    let exit = BlockId(found.exit as u32);
    let params: Vec<ValueId> = mir.blocks[found.exit]
        .params
        .clone()
        .into_iter()
        .map(|p| fresh(mir, mir.values[p.0 as usize].ty, p))
        .collect();
    let insts = stores(fields, current)
        .into_iter()
        .map(|store| {
            site(
                None,
                SsaOp::SetFixedField {
                    object: store.object,
                    value: store.value,
                    slot: store.slot,
                    offset: store.offset,
                    access: store.access,
                },
            )
        })
        .collect();
    mir.blocks.push(MirBlock {
        cold: false,
        params: params.clone(),
        insts,
        term: SsaTerm::Jump {
            target: exit,
            args: params,
        },
    });
    if let SsaTerm::Branch {
        then_blk, else_blk, ..
    } = &mut mir.blocks[found.header].term
    {
        for target in [then_blk, else_blk] {
            if *target == exit {
                *target = landing;
            }
        }
    }
}

fn fresh(mir: &mut MirProto, ty: MirTy, like: ValueId) -> ValueId {
    let reg = mir.reg(like);
    let value = ValueId(mir.values.len() as u32);
    mir.values.push(MirValue { ty });
    mir.regs.resize(value.0 as usize, reg);
    mir.regs.push(reg);
    value
}

fn targets(term: &SsaTerm) -> Vec<usize> {
    match term {
        SsaTerm::Jump { target, .. } => vec![target.0 as usize],
        SsaTerm::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
    }
}
