use std::collections::BTreeMap;

use cranelift_codegen::ir::{types, Block, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::mir::{CompileKind, MirEntryKind, MirProto};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::SsaOp;
use vn_types::FunctionProto;

use super::super::emit::RunningClosure;
use super::super::homes::Homes;
use super::super::native_abi::NativeShape;
use super::element::Views;
use super::frame_policy::needs_frame;
use super::store::{clif_ty, is_heap};
use super::FrameIo;
use vn_jit_image::Activation;
use vn_jit_image::JitHelpers;

pub(super) struct EntryFlags {
    pub frameless: bool,
    pub frame_aware: bool,
    pub abi_params: usize,
}

pub(super) fn prepare(
    proto: &FunctionProto,
    mir: &MirProto,
    kind: CompileKind,
    activation: Activation,
) -> Result<EntryFlags, String> {
    if kind != CompileKind::Call && activation == Activation::Native {
        return Err(super::NEEDS_ACTIVATION.into());
    }
    let nparams = proto.arity.saturating_sub(1);
    super::cfg::check_block_args(mir)?;
    if mir.blocks.is_empty()
        || mir.entry.0 as usize >= mir.blocks.len()
        || mir.blocks[mir.entry.0 as usize].params.len() != nparams
        || proto.param_kinds.len() != nparams
    {
        return Err("from_mir: not a leaf-compatible proto".into());
    }
    let scalar = |k: SlotKind| {
        matches!(
            k,
            SlotKind::Int
                | SlotKind::U64
                | SlotKind::Float
                | SlotKind::Bool
                | SlotKind::Char
                | SlotKind::Variant
        )
    };
    let frameless = !(mir.values.iter().any(|v| is_heap(v.ty.slot_kind()))
        || !proto.param_kinds.iter().all(|k| scalar(*k))
        || !scalar(proto.return_kind)
        || proto.upvalue_count > 0
        || mir.blocks.iter().any(|blk| {
            blk.insts
                .iter()
                .any(|i| matches!(i.op.source(), Some(SsaOp::This)) || needs_frame(mir, &i.op))
                || matches!(blk.term, vn_types::ssa::SsaTerm::Throw(_))
        }));
    let frame_aware = activation == Activation::Framed || !frameless;
    let abi_params = if kind == CompileKind::Call {
        nparams
    } else {
        0
    };
    Ok(EntryFlags {
        frameless,
        frame_aware,
        abi_params,
    })
}

pub(super) type LandingLive = BTreeMap<usize, Vec<vn_types::ssa::ValueId>>;
pub(super) type LandingError = BTreeMap<usize, vn_types::ssa::ValueId>;

pub(super) fn landing_maps(mir: &MirProto) -> Result<(LandingLive, LandingError), String> {
    let mut landing_live: LandingLive = Default::default();
    let mut landing_error: LandingError = Default::default();
    for e in &mir.secondary_entries {
        if e.kind == MirEntryKind::Catch {
            landing_live.insert(e.block.0 as usize, e.live.clone());
        }
    }
    for (h, blk) in mir.blocks.iter().enumerate() {
        for inst in &blk.insts {
            if let Some(vn_types::ssa::SsaOp::CatchParam) = inst.op.source() {
                let value = inst.dest.ok_or("from_mir: catch value without dest")?;
                landing_error.insert(h, value);
            }
        }
    }
    Ok((landing_live, landing_error))
}

pub(super) fn create_blocks(
    b: &mut FunctionBuilder,
    mir: &MirProto,
    call_entry: Option<usize>,
    landing_live: &LandingLive,
) -> Result<(Vec<Option<Block>>, Block), String> {
    let mut blocks: Vec<Option<Block>> = vec![None; mir.blocks.len()];
    let entry_blk = b.create_block();
    b.append_block_params_for_function_params(entry_blk);
    if let Some(e) = call_entry {
        blocks[e] = Some(entry_blk);
    }
    for (i, blk) in mir.blocks.iter().enumerate() {
        if Some(i) == call_entry {
            continue;
        }
        let cb = b.create_block();
        for &p in &blk.params {
            let ty = clif_ty(mir.value_ty(p)).ok_or("from_mir: unsupported block param")?;
            b.append_block_param(cb, ty);
        }
        if landing_live.contains_key(&i) {
            if !blk.params.is_empty() {
                return Err("from_mir: catch block with params".into());
            }
            b.append_block_param(cb, types::I128);
        }
        blocks[i] = Some(cb);
    }
    Ok((blocks, entry_blk))
}

pub(super) struct Reach {
    pub rpo: Vec<usize>,
    pub rpo_pos: Vec<usize>,
    pub reached: Vec<bool>,
    pub preds: Vec<Vec<usize>>,
    pub loops: Vec<vn_types::mir::LoopBody>,
    pub full_entry_stacks: Vec<Vec<usize>>,
}

pub(super) fn seal_headers_last(b: &mut FunctionBuilder, reach: &Reach, blocks: &[Option<Block>]) {
    let headers: Vec<Block> = reach
        .rpo
        .iter()
        .filter(|&&h| {
            let looped = |&p: &usize| reach.reached[p] && reach.rpo_pos[h] <= reach.rpo_pos[p];
            reach.preds[h].iter().any(looped)
        })
        .filter_map(|&h| blocks[h])
        .collect();
    let emitted: Vec<Block> = b.func.layout.blocks().collect();
    for block in emitted.into_iter().filter(|block| !headers.contains(block)) {
        b.seal_block(block);
    }
    for &header in headers.iter().rev() {
        b.seal_block(header);
    }
    b.seal_all_blocks();
}

pub(super) fn reachability(mir: &MirProto) -> Result<Reach, String> {
    let graph = vn_types::mir::FlowGraph::of(mir);
    let loops = graph.loops();
    let vn_types::mir::FlowGraph {
        rpo,
        rpo_pos,
        reached,
        preds,
    } = graph;
    let full_entry_stacks = super::try_stacks::try_entry_stacks(mir, &rpo, &reached)
        .ok_or_else(|| "from_mir: inconsistent try stacks".to_owned())?;
    Ok(Reach {
        rpo,
        rpo_pos,
        reached,
        preds,
        loops,
        full_entry_stacks,
    })
}

pub(super) struct EntryState {
    pub views: Views,
    pub exec_ctx: Value,
    pub self_abi: Option<super::context::SelfAbi>,
    pub running: RunningClosure,
    pub frame: Option<FrameIo>,
    pub this: Option<Value>,
}

pub(super) fn enter(
    b: &mut FunctionBuilder,
    mir: &MirProto,
    proto: &FunctionProto,
    helpers: &JitHelpers,
    activation: Activation,
    frame_aware: bool,
    abi_params: usize,
    shape: &NativeShape,
    entry_blk: Block,
    self_body: bool,
) -> Result<EntryState, String> {
    let views = Views::declare(b, mir);

    let entry_params = b.block_params(entry_blk).to_vec();
    if self_body {
        let expected = 2 + shape.params[1..]
            .iter()
            .map(|c| super::super::native_abi::NativeClass::of(*c).words())
            .sum::<usize>();
        if entry_params.len() != expected {
            return Err("from_mir: entry param count mismatch".into());
        }
        return Ok(EntryState {
            views,
            exec_ctx: entry_params[0],
            self_abi: Some(super::context::SelfAbi {
                depth: entry_params[1],
            }),
            running: RunningClosure::Noted {
                offset: helpers.call_layout.self_closure_off,
            },
            frame: None,
            this: None,
        });
    }
    let expected = match activation {
        Activation::Native => {
            2 + shape
                .params
                .iter()
                .map(|c| super::super::native_abi::NativeClass::of(*c).words())
                .sum::<usize>()
        }
        Activation::Framed => 4 + abi_params,
    };
    if entry_params.len() != expected {
        return Err("from_mir: entry param count mismatch".into());
    }
    let (exec_ctx, closure, base) = match activation {
        Activation::Native => (entry_params[0], entry_params[1], None),
        Activation::Framed => (entry_params[3], entry_params[1], Some(entry_params[2])),
    };
    let frame = frame_aware.then(|| FrameIo {
        exec_ctx,
        closure,
        base,
        layout: vn_types::register_meta::FrameLayout::for_proto(proto),
    });
    let this = match (&frame, activation) {
        (None, _) => None,
        (Some(_), Activation::Native) => {
            let v = b.ins().iconcat(entry_params[2], entry_params[3]);
            b.declare_value_needs_stack_map(v);
            Some(v)
        }
        (Some(f), Activation::Framed) => {
            let homes = Homes {
                exec_ctx,
                base: base.expect("a framed body has an activation"),
                layout: &f.layout,
                offsets: &helpers.frame_layout,
            };
            let v = homes.load(b, 0);
            b.declare_value_needs_stack_map(v);
            Some(v)
        }
    };
    Ok(EntryState {
        views,
        exec_ctx,
        self_abi: None,
        running: RunningClosure::Param(closure),
        frame,
        this,
    })
}
