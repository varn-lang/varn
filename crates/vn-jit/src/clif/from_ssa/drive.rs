use super::super::abi::raw_signature;
use super::super::native_abi::NativeShape;
use super::super::piece::compile_piece;
use super::{
    block, call, cfg, context, entry_plan, exceptions, hoist, induction, osr, pinned, ranges,
    self_entry, setup, stack_exit, versions, Ctx, Lowered,
};
use crate::clif::native_abi::ShapeSignatures;
use cranelift_codegen::ir::{
    types, Block, ExtFuncData, ExternalName, Function, InstBuilder, UserExternalName, UserFuncName,
    Value,
};
use cranelift_codegen::isa::OwnedTargetIsa;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use vn_jit_image::Activation;
use vn_jit_image::JitHelpers;
use vn_types::ssa::{CompileKind, SsaProto};
use vn_types::{FunctionProto, VmValue};
pub(in crate::clif) fn try_lower(
    proto: &FunctionProto,
    ssa: &SsaProto,
    constants: &[VmValue],
    helpers: &JitHelpers,
    isa: &OwnedTargetIsa,
    kind: CompileKind,
    activation: Activation,
    mut debug: Option<&mut super::super::debug::ClifDebugSink>,
) -> Result<Lowered, String> {
    if super::super::trace() {
        cfg::dump(ssa);
    }
    let flags = setup::prepare(proto, ssa, kind, activation)?;
    let entry = ssa.entry.0 as usize;
    let call_entry = (kind == CompileKind::Call).then_some(entry);

    let (landing_live, landing_error) = setup::landing_maps(ssa)?;

    let cc = isa.default_call_conv();
    let shape = NativeShape::of_proto(proto);
    let self_body = flags.frameless
        && activation == Activation::Native
        && kind == CompileKind::Call
        && ssa.blocks.iter().any(|blk| {
            blk.insts
                .iter()
                .any(|i| matches!(i.op, vn_types::ssa::SsaOp::SelfCall { .. }))
        });
    let signature = match (activation, self_body) {
        (Activation::Native, true) => shape.self_signature(),
        (Activation::Native, false) => shape.signature(),
        (Activation::Framed, _) => raw_signature(proto, flags.abi_params, cc),
    };
    let mut func = Function::with_name_signature(UserFuncName::user(0, 0), signature.clone());
    let self_sig = func.import_signature(signature);
    let self_name = func.declare_imported_user_function(UserExternalName::new(0, 0));
    let self_ref = func.import_function(ExtFuncData {
        name: ExternalName::user(self_name),
        signature: self_sig,
        colocated: true,
        patchable: false,
    });
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut func, &mut fb_ctx);

    let (blocks, entry_blk) = setup::create_blocks(&mut b, ssa, call_entry, &landing_live)?;

    let reach = setup::reachability(ssa)?;
    let entry_plan::EntryPlan {
        entries,
        exits,
        emitting,
        order,
    } = entry_plan::build(ssa, kind, &reach)?;

    b.switch_to_block(entry_blk);
    let est = setup::enter(
        &mut b,
        ssa,
        proto,
        helpers,
        activation,
        flags.frame_aware,
        flags.abi_params,
        &shape,
        entry_blk,
        self_body,
    )?;
    let scratch = call::ScratchWin::create(&mut b, call::scratch_max(ssa));
    let (no_overflow, mut version_plans) =
        ranges::analyze(ssa, &reach.preds, &reach.rpo_pos, &reach.reached);
    version_plans.retain(|plan| emitting[plan.header] && emitting[plan.preheader]);
    for plan in &mut version_plans {
        let body = cfg::loop_body(&reach.preds, &reach.rpo_pos, &reach.reached, plan.header);
        plan.entered_midway = entries.iter().any(|e| body.contains(&(e.block.0 as usize)));
    }
    let mut carried = Default::default();
    osr::carried(&mut b, ssa, &entries, &exits, &mut carried);
    osr::versioned(
        &mut b,
        ssa,
        &version_plans,
        &reach.preds,
        &reach.rpo_pos,
        &reach.reached,
        &mut carried,
    );
    let redundant_self_guards = if self_body {
        self_entry::redundant_guards(ssa, &reach)
    } else {
        Default::default()
    };
    let entry_stacks = reach.full_entry_stacks.clone();
    let mut clif_map: std::collections::BTreeMap<usize, Block> = Default::default();
    for h in landing_live.keys() {
        if let Some(cb) = blocks[*h] {
            clif_map.insert(*h, cb);
        }
    }
    let err_ret = if flags.frame_aware {
        Some(b.create_block())
    } else {
        None
    };
    let try_live = exceptions::try_live_set(ssa);
    let mut ctx = Ctx {
        cc,
        helpers,
        ssa,
        proto,
        constants,
        fusable_cmp: super::fusion::fusable_compares(ssa),
        fuse_ok: std::cell::Cell::new(false),
        pending_cmp: Default::default(),
        sso_consts: ssa
            .blocks
            .iter()
            .flat_map(|blk| &blk.insts)
            .filter_map(|inst| match (inst.def(), &inst.op) {
                (Some(d), vn_types::ssa::SsaOp::ConstStr(text)) => {
                    VmValue::try_from_sso(text).map(|v| {
                        (
                            d,
                            super::super::generic::SsoConst {
                                tag: v.raw_tag(),
                                payload: v.raw_payload(),
                                on_rhs: false,
                            },
                        )
                    })
                }
                (_, _) => None,
            })
            .collect(),
        self_ref,
        self_abi: est.self_abi,
        redundant_self_guards,
        arg_word_base: if self_body {
            2
        } else {
            2 + super::super::native_abi::NativeClass::of(shape.params[0]).words()
        },
        exec_ctx: est.exec_ctx,
        frame: est.frame,
        activation,
        this: est.this,
        has_round: super::super::floats::has_round_support(isa),
        views: est.views,
        in_range_steps: induction::in_range_steps(
            ssa,
            &reach.preds,
            &reach.rpo_pos,
            &reach.reached,
        ),
        no_overflow,
        fast_bounds: rustc_hash::FxHashSet::default(),
        elide: std::cell::Cell::new(false),
        pinned_bodies: Default::default(),
        emitting_block: std::cell::Cell::new(usize::MAX),
        home_addrs: Default::default(),
        natives: Default::default(),
        scratch,
        carried,
        fused_awaits: super::extra::fused_await_calls(ssa, &try_live),
        try_live,
        pure_try: Default::default(),
        site_ip: Default::default(),
    };
    {
        let mut st = ctx.pure_try.borrow_mut();
        st.entry_stacks = entry_stacks;
        st.landing_error = landing_error;
        st.clif_map = clif_map;
        st.err_ret = err_ret;
        st.stack = Vec::new();
    }

    if let Some(frame) = &ctx.frame {
        stack_exit::publish(&mut b, helpers, frame.exec_ctx);
    }
    if !matches!(kind, CompileKind::Resume(_))
        && let Some(frame) = &ctx.frame
    {
        let zero = b.ins().iconst(types::I64, 0);
        b.ins().store(
            cranelift_codegen::ir::MemFlagsData::trusted(),
            zero,
            frame.exec_ctx,
            helpers.jit_error_flag_offset as i32,
        );
    }
    let mut values: Vec<Option<Value>> = vec![None; ssa.values.len()];
    let pins = match kind {
        CompileKind::Resume(_) => std::collections::BTreeMap::new(),
        CompileKind::Call | CompileKind::Loops => {
            let plan = pinned::compute(ssa, &reach.preds, &reach.rpo_pos, &reach.reached);
            *ctx.pinned_bodies.borrow_mut() = plan.bodies;
            plan.prefill
        }
    };
    super::pinned::trace_pins(proto, &pins);

    let global_src = hoist::global_sources(ssa);

    let (loop_headers, loop_bodies) =
        ranges::loop_sets(ssa, &reach.preds, &reach.rpo_pos, &reach.reached);
    let hoist_at = hoist::plan_hoists(
        ssa,
        &reach.preds,
        &reach.reached,
        &loop_headers,
        &loop_bodies,
        ctx.frame.is_some(),
    );
    let mut hoist_vars = std::collections::BTreeMap::new();
    for &(h, slot) in hoist_at.values().flatten() {
        hoist_vars.entry((h, slot)).or_insert_with(|| {
            let var = b.declare_var(types::I128);
            b.declare_var_needs_stack_map(var);
            var
        });
    }
    let mut hoisted: std::collections::BTreeSet<(usize, u32)> = Default::default();
    let state = osr::LoopState {
        loop_bodies: &loop_bodies,
        hoist_vars: &hoist_vars,
    };
    osr::emit_stubs(&mut b, &ctx, &mut values, kind, &entries, &blocks, &state)?;

    let plans = version_plans;
    let mut plan_by_pre: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    for (idx, pl) in plans.iter().enumerate() {
        plan_by_pre.entry(pl.preheader).or_insert(idx);
        ctx.fast_bounds.extend(pl.elide.iter().copied());
    }
    if super::super::trace() && (!plans.is_empty() || !hoist_at.is_empty()) {
        eprintln!(
            "clif: versions {} hoists {:?} fn={}",
            plans.len(),
            hoist_at,
            proto.name.as_deref().unwrap_or("<module>")
        );
    }
    let vmaps = versions::build_clones(
        &mut b,
        ssa,
        &plans,
        &reach.preds,
        &reach.rpo_pos,
        &reach.reached,
        &blocks,
    )?;
    let mut emitted = vec![false; ssa.blocks.len()];

    let shared = context::Shared {
        ssa,
        preds: &reach.preds,
        rpo: &order,
        rpo_pos: &reach.rpo_pos,
        shape: &shape,
        global_src: &global_src,
        pins: &pins,
        hoist_at: &hoist_at,
        hoist_vars: &hoist_vars,
        loop_bodies: &loop_bodies,
        landing_live: &landing_live,
        blocks: &blocks,
    };

    for (n, i) in order.iter().enumerate() {
        let i = *i;
        if emitted[i] {
            continue;
        }
        if let Some(exit) = exits.get(&i) {
            let cb = blocks[i].expect("block created");
            osr::emit_exit(&mut b, &ctx, &mut values, exit, cb)
                .map_err(|e| format!("{e} [salida {i}]"))?;
            emitted[i] = true;
            continue;
        }
        if let Some(&pi) = plan_by_pre.get(&i) {
            versions::lower_versioned(
                &mut b,
                &ctx,
                &mut values,
                &mut emitted,
                &mut hoisted,
                &shared,
                context::VersionSel {
                    plans: &plans,
                    vmaps: &vmaps,
                    pi,
                    i,
                    n,
                    entry,
                },
            )?;
            continue;
        }
        let cb = blocks[i].expect("block created");
        let is_call_entry = Some(i) == call_entry;
        block::lower_block(
            &mut b,
            &ctx,
            &mut values,
            &blocks,
            &mut hoisted,
            &shared,
            context::BlockJob {
                ssa_idx: i,
                clif_blk: cb,
                is_call_entry,
                do_prefill: true,
                elide_flag: false,
                is_clone: false,
                skip_term: false,
                rpo_n: n,
                keep_defs: false,
            },
        )
        .map_err(|e| format!("{e} [bloque {i}]"))?;
        emitted[i] = true;
    }

    for (i, cb) in blocks.iter().enumerate() {
        if !emitting[i] {
            b.switch_to_block(cb.expect("block created"));
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::user(1).expect("non-zero trap code"));
        }
    }

    exceptions::emit_pure_err_ret(&mut b, &ctx)?;

    b.seal_all_blocks();
    b.finalize(isa.frontend_config());
    super::super::debug::capture_ir(&mut debug, &func);
    super::super::debug::capture_kinds_ssa(&mut debug, ssa);
    let frameless = flags.frameless;
    let body = compile_piece(func, isa)?;
    let (piece, self_body) = if self_body {
        (super::self_entry::build(&shape, helpers, isa)?, Some(body))
    } else {
        (body, None)
    };
    Ok(Lowered {
        piece,
        self_body,
        natives: ctx.natives.take(),
        frameless,
        loop_entries: if kind == CompileKind::Loops {
            entries.iter().map(|e| e.ip).collect()
        } else {
            Vec::new()
        },
    })
}
