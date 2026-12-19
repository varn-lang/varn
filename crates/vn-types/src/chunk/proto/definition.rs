use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::super::inline_cache::{DirectCallSlot, FeedbackVector, PolyICSlot};
use super::super::literal::opt_rc_str_serde;
use super::super::Chunk;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ImportLayout {
    pub source: Arc<str>,
    pub slots: Vec<(Arc<str>, u16)>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FunctionProto {
    #[serde(with = "opt_rc_str_serde")]
    pub name: Option<Arc<str>>,
    pub arity: usize,

    pub export_names: Vec<Arc<str>>,

    #[serde(default)]
    pub import_layouts: Vec<ImportLayout>,

    pub register_count: u16,
    pub has_rest: bool,
    #[serde(default)]
    pub type_args: bool,
    #[serde(default)]
    pub checks_params: bool,
    pub is_async: bool,
    pub is_generator: bool,
    pub has_this: bool,
    pub upvalue_count: usize,
    pub cache_count: usize,

    pub direct_count: usize,
    pub chunk: Chunk,

    #[serde(default)]
    pub locals: Vec<super::records::LocalDebug>,

    #[serde(default)]
    pub debug_globals: Vec<std::sync::Arc<str>>,

    #[serde(default)]
    pub state_size: u16,

    #[serde(default)]
    pub global_count: u32,

    #[serde(default)]
    pub register_meta: Vec<crate::register_meta::RegisterMeta>,

    #[serde(default)]
    pub exception_table: Vec<super::records::ExceptionRange>,

    #[serde(default)]
    pub param_kinds: Vec<crate::register_meta::SlotKind>,

    #[serde(default = "slot_kind_dynamic")]
    pub return_kind: crate::register_meta::SlotKind,

    #[serde(skip, default)]
    pub resolved_shapes: RefCell<Vec<(u32, Rc<crate::Shape>)>>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_entry: std::cell::Cell<Option<crate::JitFn>>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_native: std::cell::Cell<usize>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_native_sig: std::cell::Cell<u64>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_host: std::cell::Cell<usize>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_code: std::cell::RefCell<Option<Rc<dyn std::any::Any>>>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_failed: std::cell::Cell<bool>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_pending: RefCell<Option<(u64, Rc<dyn PendingCompile>)>>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_epoch: std::cell::Cell<u64>,

    #[serde(skip)]
    #[serde(default)]
    pub backedge_memo: std::cell::Cell<u8>,

    #[serde(skip, default = "proto_ic_default")]
    pub ic_cache: Rc<RefCell<Vec<PolyICSlot>>>,

    #[serde(skip, default = "proto_feedback_default")]
    pub feedback: Rc<RefCell<FeedbackVector>>,

    #[serde(skip, default = "proto_direct_cache_default")]
    pub direct_cache: Rc<RefCell<Vec<DirectCallSlot>>>,

    #[serde(skip)]
    #[serde(default)]
    pub frame_layout: std::cell::OnceCell<Rc<crate::register_meta::FrameLayout>>,

    #[serde(skip)]
    #[serde(default)]
    pub static_closure_val: std::cell::Cell<u64>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_entry_count: std::cell::Cell<u32>,

    #[serde(skip)]
    #[serde(default)]
    pub backedge_count: std::cell::Cell<u32>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_loops: std::cell::RefCell<Option<LoopsCode>>,

    #[serde(skip)]
    #[serde(default)]
    pub jit_resume: std::cell::RefCell<Vec<ResumeCode>>,

    #[serde(default)]
    pub mir: crate::mir::PortableMir,

    #[serde(default)]
    pub suspend_live: Vec<super::records::SuspendLive>,

    #[serde(default)]
    pub generator_homes: Vec<u16>,

    #[serde(default)]
    pub param_contract: Option<super::records::ParamContract>,

    #[serde(skip)]
    #[serde(default)]
    pub param_types: std::cell::OnceCell<Option<vn_core::TypeDesc>>,
}

fn slot_kind_dynamic() -> crate::register_meta::SlotKind {
    crate::register_meta::SlotKind::Dynamic
}

#[derive(Clone, Debug)]
pub struct InstalledEntry {
    pub entry: crate::JitFn,
    pub code: Rc<dyn std::any::Any>,
}

pub trait PendingCompile: std::any::Any + std::fmt::Debug {
    fn in_flight(&self) -> bool;
}

#[derive(Clone, Debug)]
pub enum CodeState<T> {
    Pending(Rc<dyn PendingCompile>),
    Failed,
    Ready(T),
}

#[derive(Clone, Debug)]
pub struct LoopsCode {
    pub epoch: u64,
    pub state: CodeState<(InstalledEntry, Vec<u32>)>,
}

#[derive(Clone, Debug)]
pub struct ResumeCode {
    pub ip: usize,
    pub epoch: u64,
    pub state: CodeState<InstalledEntry>,
}

pub enum OsrLookup {
    Uncompiled,
    Pending(Rc<dyn PendingCompile>),
    Unavailable,
    Ready(crate::JitFn),
}

fn proto_ic_default() -> Rc<RefCell<Vec<PolyICSlot>>> {
    Rc::new(RefCell::new(Vec::new()))
}

fn proto_feedback_default() -> Rc<RefCell<FeedbackVector>> {
    Rc::new(RefCell::new(FeedbackVector::default()))
}

fn proto_direct_cache_default() -> Rc<RefCell<Vec<DirectCallSlot>>> {
    Rc::new(RefCell::new(Vec::new()))
}
