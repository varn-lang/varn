use cranelift_codegen::ir::{Block, FuncRef, Value};
use cranelift_codegen::isa::CallConv;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use vn_types::mir::MirProto;
use vn_types::register_meta::FrameLayout;
use vn_types::ssa::ValueId;
use vn_types::{FunctionProto, VmValue};

use super::super::native_abi::NativeShape;
use super::super::piece::CompiledPiece;
use super::call;
use super::range_versioning::VersionPlan;
use super::setup::LandingLive;
use super::versions::VersionClones;
use super::views;
use vn_jit_image::Activation;
use vn_jit_image::JitHelpers;

pub(super) struct FrameIo {
    pub exec_ctx: Value,
    pub closure: Value,
    pub base: Option<Value>,

    pub layout: FrameLayout,
}

pub(super) struct SelfAbi {
    pub depth: Value,
}

pub(super) struct Ctx<'a> {
    pub cc: CallConv,
    pub helpers: &'a JitHelpers,
    pub mir: &'a MirProto,
    pub proto: &'a FunctionProto,

    pub constants: &'a [VmValue],

    pub fusable_cmp: FxHashSet<ValueId>,

    pub fuse_ok: std::cell::Cell<bool>,

    pub pending_cmp: std::cell::RefCell<Option<super::super::generic::PendingStrCmp>>,

    pub sso_consts: FxHashMap<ValueId, super::super::generic::SsoConst>,
    pub self_ref: FuncRef,

    pub self_abi: Option<SelfAbi>,

    pub redundant_self_guards: FxHashSet<u32>,

    pub arg_word_base: usize,

    pub exec_ctx: Value,

    pub frame: Option<FrameIo>,
    pub activation: Activation,

    pub this: Option<Value>,

    pub has_round: bool,

    pub views: views::Views,

    pub in_range_steps: FxHashSet<ValueId>,

    pub no_overflow: FxHashSet<ValueId>,

    pub fast_bounds: FxHashSet<ValueId>,

    pub elide: std::cell::Cell<bool>,

    pub pinned_bodies:
        std::cell::RefCell<std::collections::BTreeMap<ValueId, std::collections::BTreeSet<usize>>>,

    pub emitting_block: std::cell::Cell<usize>,

    pub site_ip: std::cell::Cell<u32>,

    pub carried: FxHashMap<ValueId, cranelift_frontend::Variable>,

    pub try_live: FxHashSet<ValueId>,

    pub fused_awaits: FxHashMap<ValueId, (ValueId, Vec<ValueId>)>,

    pub pure_try: std::cell::RefCell<PureTryState>,

    pub home_addrs: std::cell::RefCell<FxHashMap<(cranelift_codegen::ir::Block, u32), Value>>,

    pub natives: std::cell::RefCell<Vec<u64>>,

    pub scratch: Option<call::ScratchWin>,
}

pub(in crate::clif) const NEEDS_ACTIVATION: &str = "from_mir: body needs a FrameStore activation";

/// Invariant lowering inputs for one function: everything both block drivers
/// read but never rebind. Built once per function in `drive`.
pub(super) struct Shared<'a> {
    pub mir: &'a MirProto,
    pub preds: &'a [Vec<usize>],
    pub rpo: &'a [usize],
    pub rpo_pos: &'a [usize],
    pub shape: &'a NativeShape,
    pub global_src: &'a BTreeMap<ValueId, u32>,
    pub pins: &'a BTreeMap<usize, Vec<ValueId>>,
    pub hoist_at: &'a BTreeMap<usize, Vec<(usize, u32)>>,
    pub hoist_vars: &'a BTreeMap<(usize, u32), cranelift_frontend::Variable>,
    pub loop_bodies: &'a FxHashMap<usize, FxHashSet<usize>>,
    pub landing_live: &'a LandingLive,
    pub blocks: &'a [Option<Block>],
}

/// Per-block varying inputs for `lower_block`: indices, the entry block and
/// the codegen switches. Passed by value; every field is named at each call
/// site so positional flag soup cannot silently swap.
#[derive(Clone, Copy)]
pub(super) struct BlockJob {
    pub ssa_idx: usize,
    pub clif_blk: Block,
    pub is_call_entry: bool,
    pub do_prefill: bool,
    pub elide_flag: bool,
    pub is_clone: bool,
    pub skip_term: bool,
    pub rpo_n: usize,
    pub keep_defs: bool,
}

/// Version selection for `lower_versioned`: which plan and block of it to
/// lower, over the shared inputs above.
#[derive(Clone, Copy)]
pub(super) struct VersionSel<'a> {
    pub plans: &'a [VersionPlan],
    pub vmaps: &'a [VersionClones],
    pub pi: usize,
    pub i: usize,
    pub n: usize,
    pub entry: usize,
}

#[derive(Default)]
pub(super) struct PureTryState {
    pub err_ret: Option<cranelift_codegen::ir::Block>,
    pub entry_stacks: Vec<Vec<usize>>,
    pub landing_error: std::collections::BTreeMap<usize, ValueId>,
    pub clif_map: std::collections::BTreeMap<usize, cranelift_codegen::ir::Block>,
    pub stack: Vec<usize>,
}

pub(in crate::clif) struct Lowered {
    pub piece: CompiledPiece,

    pub self_body: Option<CompiledPiece>,

    pub natives: Vec<u64>,

    pub frameless: bool,

    pub loop_entries: Vec<u32>,
}

impl Ctx<'_> {
    pub(super) fn frame_for(&self, op: &str) -> Result<&FrameIo, String> {
        self.frame
            .as_ref()
            .ok_or_else(|| format!("from_mir: {op} without a frame"))
    }

    pub(super) fn exits(
        &self,
        b: &mut cranelift_frontend::FunctionBuilder,
    ) -> (
        Option<cranelift_codegen::ir::Block>,
        Option<cranelift_codegen::ir::Block>,
    ) {
        let mut st = self.pure_try.borrow_mut();
        let landing = st.stack.last().and_then(|h| st.clif_map.get(h).copied());
        if landing.is_none() && st.err_ret.is_none() {
            st.err_ret = Some(b.create_block());
        }
        (landing, st.err_ret)
    }
}
