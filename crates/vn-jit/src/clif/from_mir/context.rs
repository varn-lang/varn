use cranelift_codegen::ir::{Block, FuncRef, Value};
use cranelift_codegen::isa::CallConv;
use rustc_hash::{FxHashMap, FxHashSet};
use vn_types::mir::{MirProto, MirTy, RefShape};
use vn_types::register_meta::FrameLayout;
use vn_types::ssa::ValueId;
use vn_types::{FunctionProto, VmValue};

use super::super::native_abi::NativeShape;
use super::super::piece::CompiledPiece;
use super::call;
use super::setup::LandingLive;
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
    pub unwind: std::cell::RefCell<Vec<(vn_types::mir::FieldStore, Value, Value)>>,

    pub pending_cmp: std::cell::RefCell<Option<super::super::generic::PendingStrCmp>>,

    pub sso_consts: FxHashMap<ValueId, super::super::generic::SsoConst>,
    pub self_ref: FuncRef,

    pub self_abi: Option<SelfAbi>,

    pub redundant_self_guards: FxHashSet<u32>,

    pub arg_word_base: usize,

    pub exec_ctx: Value,

    pub frame: Option<FrameIo>,
    pub collects: bool,
    pub running: crate::clif::emit::RunningClosure,
    pub activation: Activation,

    pub this: Option<Value>,

    pub has_round: bool,

    pub views: super::element::Views,

    pub in_range_steps: FxHashSet<ValueId>,

    pub no_overflow: FxHashSet<ValueId>,

    pub site_ip: std::cell::Cell<u32>,

    pub carried: FxHashMap<ValueId, cranelift_frontend::Variable>,

    pub try_live: FxHashSet<ValueId>,

    pub fused_awaits: FxHashMap<ValueId, super::extra::FusedAwait>,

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
    pub rpo_pos: &'a [usize],
    pub loops: &'a [vn_types::mir::LoopBody],
    pub shape: &'a NativeShape,
    pub landing_live: &'a LandingLive,
}

#[derive(Clone, Copy)]
pub(super) struct View<'a> {
    pub blocks: &'a [Option<Block>],
    pub entrances: &'a std::collections::BTreeMap<usize, Block>,
}

impl View<'_> {
    pub fn target(&self, id: vn_types::ssa::BlockId, goes_back: bool) -> Result<Block, String> {
        let at = id.0 as usize;
        self.entrances
            .get(&at)
            .filter(|_| !goes_back)
            .or(self.blocks.get(at).and_then(Option::as_ref))
            .copied()
            .ok_or_else(|| format!("from_mir: block {id} not created"))
    }
}

/// Per-block varying inputs for `lower_block`: indices, the entry block and
/// the codegen switches. Passed by value; every field is named at each call
/// site so positional flag soup cannot silently swap.
#[derive(Clone, Copy)]
pub(super) struct BlockJob {
    pub ssa_idx: usize,
    pub clif_blk: Block,
    pub is_call_entry: bool,
    pub rpo_n: usize,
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
}

impl Shared<'_> {
    pub fn leaves_loop(&self, from: usize, to: vn_types::ssa::BlockId) -> bool {
        self.loops
            .iter()
            .filter(|body| body.contains(&from))
            .min_by_key(|body| body.len())
            .is_some_and(|innermost| !innermost.contains(&(to.0 as usize)))
    }
}

impl Ctx<'_> {
    pub(super) fn holds_instance(&self, value: ValueId) -> bool {
        matches!(
            self.mir.values[value.0 as usize].ty,
            MirTy::Ref {
                shape: RefShape::Instance,
                nullable: false,
            }
        )
    }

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
