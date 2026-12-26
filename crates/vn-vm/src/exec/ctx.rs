use crate::closure::VmUpvalue;
use crate::frame::TryHandler;
use crate::globals::GlobalStore;
use crate::heap::Heap;
use crate::loader::ModuleLoader;
use crate::profile::{HotspotCounters, ProfileCounters};
use crate::value::VmValue;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_types::FunctionProto;

use crate::linker::Linker;

use super::VmSuspend;

type SharedModules = Rc<std::cell::UnsafeCell<FxHashMap<ModuleId, VmValue>>>;
type SharedProtoPools =
    Rc<std::cell::UnsafeCell<FxHashMap<usize, (Rc<FunctionProto>, Rc<Vec<VmValue>>)>>>;
type SharedStaticClosures =
    Rc<std::cell::UnsafeCell<FxHashMap<usize, (Rc<FunctionProto>, VmValue)>>>;
type SharedMetadata = Rc<std::cell::UnsafeCell<FxHashMap<String, FxHashMap<String, VmValue>>>>;
type SharedHashableKeys = Rc<std::cell::UnsafeCell<FxHashMap<(u32, i64), Vec<VmValue>>>>;

#[repr(C)]
pub struct JitState {
    pub panic_error: Option<VmValue>,
    pub panic_obj: Option<crate::error::RuntimeError>,
    pub native_result: VmValue,
    pub error_flag: u64,
    pub leave_at: u64,
    pub suspended: u64,
    pub osr_ip: u64,
    pub stack_floor: u64,
    pub classes: *const vn_types::value::ClassDirectory,
    pub self_closure: *const crate::closure::VmClosure,
    pub self_depth: usize,
    pub raised_ip: usize,
    pub raise_pushed: bool,
    pub unwound: Vec<usize>,
    pub exit: vn_jit_image::stack_roots::JitExit,
    pub exits_saved: Vec<vn_jit_image::stack_roots::JitExit>,
    pub osr_request: Option<vn_types::mir::OsrRequest>,
    pub generator_frame: *const std::cell::Cell<VmValue>,
}

impl JitState {
    fn fresh(stack_floor: u64) -> Self {
        Self {
            panic_error: None,
            panic_obj: None,
            generator_frame: std::ptr::null(),
            native_result: VmValue::null(),
            error_flag: 0,
            leave_at: 0,
            suspended: 0,
            osr_ip: 0,
            stack_floor,
            classes: vn_types::value::ClassDirectory::of_thread(),
            self_closure: std::ptr::null(),
            self_depth: 0,
            raised_ip: 0,
            raise_pushed: false,
            unwound: Vec::new(),
            exit: vn_jit_image::stack_roots::JitExit::default(),
            exits_saved: Vec::new(),
            osr_request: None,
        }
    }

    fn fork_from(&self) -> Self {
        Self {
            panic_error: None,
            panic_obj: None,
            generator_frame: std::ptr::null(),
            native_result: VmValue::null(),
            error_flag: 0,
            leave_at: 0,
            suspended: 0,
            osr_ip: 0,
            stack_floor: self.stack_floor,
            classes: vn_types::value::ClassDirectory::of_thread(),
            self_closure: std::ptr::null(),
            self_depth: 0,
            raised_ip: 0,
            raise_pushed: false,
            unwound: Vec::new(),
            exit: vn_jit_image::stack_roots::JitExit::default(),
            exits_saved: Vec::new(),
            osr_request: None,
        }
    }
}

#[repr(C)]
pub struct ModuleState {
    pub table: SharedModules,
    pub precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
    pub loader: Option<std::sync::Arc<dyn ModuleLoader + Send + Sync>>,
    pub linker: Linker,
    pub exports: FxHashMap<usize, VmValue>,
    pub main_globals: Option<crate::globals::ModuleGlobals>,
    pub entry: Option<String>,
    pub metadata: SharedMetadata,
    pub constants: SharedProtoPools,
    pub closures: SharedStaticClosures,
}

impl ModuleState {
    fn fresh() -> Self {
        Self {
            table: Rc::new(std::cell::UnsafeCell::new(FxHashMap::default())),
            precompiled: Rc::new(FxHashMap::default()),
            loader: None,
            linker: Linker::new(),
            exports: FxHashMap::default(),
            main_globals: None,
            entry: None,
            metadata: Rc::new(std::cell::UnsafeCell::new(FxHashMap::default())),
            constants: Rc::new(std::cell::UnsafeCell::new(FxHashMap::default())),
            closures: Rc::new(std::cell::UnsafeCell::new(FxHashMap::default())),
        }
    }

    fn fork_from(&self) -> Self {
        Self {
            table: Rc::clone(&self.table),
            precompiled: Rc::clone(&self.precompiled),
            loader: self.loader.clone(),
            linker: self.linker.share(),
            exports: FxHashMap::default(),
            main_globals: None,
            entry: None,
            metadata: Rc::clone(&self.metadata),
            constants: Rc::clone(&self.constants),
            closures: Rc::clone(&self.closures),
        }
    }
}

#[repr(C)]
pub struct ProfileState {
    pub opcode_counts: Option<Rc<Vec<std::sync::atomic::AtomicU64>>>,
    pub counters: Option<Arc<ProfileCounters>>,
    pub hotspots: Option<Rc<RefCell<HotspotCounters>>>,
}

impl ProfileState {
    fn fresh() -> Self {
        Self {
            opcode_counts: None,
            counters: None,
            hotspots: None,
        }
    }

    fn fork_from(&self) -> Self {
        let _ = self;
        Self::fresh()
    }
}

#[repr(C)]
pub struct ExecCtx {
    pub stack: crate::frame_store::FrameStore,
    pub frames: crate::frame_stack::FrameStack,

    pub globals: Rc<std::cell::UnsafeCell<GlobalStore>>,
    pub heap: Heap,
    pub try_handlers: Vec<TryHandler>,
    pub modules: ModuleState,
    pub settings: crate::settings::ExecSettings,
    pub engine: &'static crate::exec::engine::Engine,
    pub open_upvalues: Vec<(crate::frame_store::SlotAddr, VmUpvalue)>,
    pub(crate) detached_upvalues: Vec<(crate::frame_store::SlotAddr, VmUpvalue)>,
    pub pending_constructors: Vec<(usize, VmValue)>,
    pub(crate) member_cache: super::ops::interface::MemberCache,
    pub worker_entry: Rc<std::cell::Cell<bool>>,
    pub enum_templates: rustc_hash::FxHashMap<(usize, usize, usize), VmValue>,
    pub pending_setters: Vec<(usize, VmValue)>,
    pub vm_suspend: Option<VmSuspend>,
    pub(crate) task_output: Option<Rc<crate::task::TaskCell>>,
    pub profile: ProfileState,

    pub jit: JitState,
    pub str_ranges: Vec<(usize, usize)>,
    pub(crate) str_parts: Vec<VmValue>,
    pub(crate) json_shapes: Vec<super::ctx_json::CacheEntry>,
    pub(crate) json_hints: Vec<usize>,
    pub(crate) json_scratch: String,
    pub(crate) declared_objects:
        rustc_hash::FxHashMap<usize, std::rc::Rc<super::ctx_json::DeclaredObject>>,
    pub resources: Rc<std::cell::UnsafeCell<vn_types::ResourceStore>>,

    pub(crate) running_generators: Vec<std::rc::Rc<crate::generator::GenState>>,
    pub(crate) core_cache: super::core_export::CoreCache,
    pub capabilities: Rc<vn_types::capabilities::CapabilitySet>,
    pub print_silent: bool,
    pub fs_root: Option<std::path::PathBuf>,

    pub(crate) hashable_keys: SharedHashableKeys,

    pub stage: Vec<VmValue>,

    pub(crate) task_queue: Rc<super::scheduler::TaskQueue>,

    pub debug: Option<crate::debug::SharedDebug>,
}

impl ExecCtx {
    pub(crate) fn new(
        mut globals: GlobalStore,
        settings: crate::settings::ExecSettings,
        engine: &'static crate::exec::engine::Engine,
    ) -> Self {
        let mut heap = Heap::new(&settings);

        let fresh = globals.values.is_empty();
        if fresh {
            globals = GlobalStore::with_native_layout(&mut heap);
        }

        let mut ctx = Self {
            stack: crate::frame_store::FrameStore::new(),
            frames: crate::frame_stack::FrameStack::with_capacity(512),
            globals: Rc::new(std::cell::UnsafeCell::new(globals)),
            heap,
            try_handlers: Vec::new(),
            modules: ModuleState::fresh(),
            settings,
            engine,
            open_upvalues: Vec::new(),
            detached_upvalues: Vec::new(),
            pending_constructors: Vec::new(),
            core_cache: Default::default(),
            member_cache: super::ops::interface::MemberCache::new(),
            worker_entry: Rc::new(std::cell::Cell::new(false)),
            enum_templates: rustc_hash::FxHashMap::default(),
            pending_setters: Vec::new(),
            vm_suspend: None,
            task_output: None,
            profile: ProfileState::fresh(),
            jit: JitState::fresh(crate::frame::native_stack_floor()),
            str_ranges: Vec::new(),
            str_parts: Vec::new(),
            json_shapes: Vec::new(),
            json_hints: Vec::new(),
            json_scratch: Default::default(),
            declared_objects: Default::default(),
            resources: Rc::new(std::cell::UnsafeCell::new(vn_types::ResourceStore::new())),
            running_generators: Vec::new(),
            capabilities: Rc::new(vn_types::capabilities::CapabilitySet::allow_all()),
            print_silent: false,
            fs_root: None,
            hashable_keys: Rc::new(std::cell::UnsafeCell::new(FxHashMap::default())),
            stage: Vec::with_capacity(32),
            task_queue: Rc::default(),
            debug: None,
        };

        if fresh {
            ctx.init_intrinsics();
            ctx.preload_strings();
        }

        ctx.validate_jit_safepoint_offsets();
        ctx
    }

    fn validate_jit_safepoint_offsets(&self) {
        unsafe {
            let base = self as *const ExecCtx as *const u8;
            let rcbox = *(base.add(std::mem::offset_of!(ExecCtx, heap)) as *const *const u8);
            assert_eq!(
                rcbox,
                self.heap.rcbox_ptr_for_validation(),
                "JIT safepoint: ExecCtx.heap does not point at the expected RcBox"
            );
            let len = *(rcbox.add(Heap::young_len_byte_offset_from_rcbox()) as *const usize);
            assert_eq!(
                len,
                self.heap.young.len(),
                "JIT safepoint: young length offset chain is stale"
            );
            let limit = *(rcbox.add(Heap::young_limit_byte_offset_from_rcbox()) as *const u64);
            assert_eq!(
                limit, self.heap.young.limit_cells,
                "JIT safepoint: young limit offset chain is stale"
            );
        }
    }

    fn preload_strings(&mut self) {
        const COMMON_STRINGS: &[&str] = &[
            "PASSED",
            "FAILED",
            "error",
            vn_core::MemberKey::Message.name(),
            "result",
            vn_core::MemberKey::Length.name(),
            vn_core::MemberKey::Name.name(),
            vn_core::MemberKey::Type.name(),
            "ok",
            "err",
            "true",
            "false",
            vn_core::MemberKey::ToString.name(),
            vn_core::MemberKey::ValueOf.name(),
            vn_core::TokenKind::Constructor.as_str(),
        ];
        for s in COMMON_STRINGS {
            self.heap.alloc_str_interned(s);
        }
    }

    fn init_intrinsics(&mut self) {
        let names = [
            vn_core::RuntimeKind::Array.name(),
            vn_core::RuntimeKind::Str.name(),
            vn_core::RuntimeKind::Int.name(),
            vn_core::RuntimeKind::U64.name(),
            vn_core::RuntimeKind::Float.name(),
            vn_core::RuntimeKind::Decimal.name(),
            vn_core::RuntimeKind::Bool.name(),
            vn_core::RuntimeKind::Char.name(),
            vn_core::RuntimeKind::Map.name(),
            vn_core::RuntimeKind::Set.name(),
            vn_core::RuntimeKind::Range.name(),
            vn_core::RuntimeErrorKind::Error.name(),
            vn_core::RuntimeErrorKind::TypeError.name(),
            vn_core::RuntimeErrorKind::RangeError.name(),
            vn_core::RuntimeErrorKind::IntegerOverflow.name(),
            vn_core::RuntimeErrorKind::DivisionByZero.name(),
            vn_core::RuntimeErrorKind::MatchError.name(),
        ];
        for name in names {
            if let Some(nv) = self.globals_ref().get_by_name(name)
                && let Some(obj) = self.heap.get(nv.as_heap())
            {
                match obj {
                    crate::heap::HeapObj::Class(cls) => {
                        let cls = cls.clone();
                        self.heap.set_intrinsic_class(name, cls);
                    }
                    crate::heap::HeapObj::NativeFn(f, _, mask) => {
                        let (f, mask) = (*f, *mask);
                        if let Ok(class_nv) = self.invoke_native(f, mask, &[])
                            && let Some(crate::heap::HeapObj::Class(cls)) =
                                self.heap.get(class_nv.as_heap())
                        {
                            let cls = cls.clone();
                            self.heap.set_intrinsic_class(name, cls);
                            self.globals_mut().set_by_name(name, class_nv);
                        }
                    }
                    crate::heap::HeapObj::Str(..)
                    | crate::heap::HeapObj::Array(_)
                    | crate::heap::HeapObj::Tuple(_)
                    | crate::heap::HeapObj::Object(_)
                    | crate::heap::HeapObj::Buffer(_)
                    | crate::heap::HeapObj::Module(_)
                    | crate::heap::HeapObj::FrozenModule(_)
                    | crate::heap::HeapObj::VmClosure(_)
                    | crate::heap::HeapObj::BoundMethod(_)
                    | crate::heap::HeapObj::Map(_)
                    | crate::heap::HeapObj::Set(_)
                    | crate::heap::HeapObj::Task(_)
                    | crate::heap::HeapObj::TaskHandle(_)
                    | crate::heap::HeapObj::Range(_)
                    | crate::heap::HeapObj::BigInt(_)
                    | crate::heap::HeapObj::Decimal(_)
                    | crate::heap::HeapObj::Generator(_)
                    | crate::heap::HeapObj::Spread(_)
                    | crate::heap::HeapObj::Upvalue(_) => {}
                }
            }
        }
    }

    pub fn globals_ref(&self) -> &GlobalStore {
        unsafe { &*self.globals.get() }
    }

    pub fn globals_mut(&mut self) -> &mut GlobalStore {
        unsafe { &mut *self.globals.get() }
    }

    pub(crate) fn modules_ref(&self) -> &FxHashMap<ModuleId, VmValue> {
        unsafe { &*self.modules.table.get() }
    }

    pub fn register_module(&mut self, id: ModuleId, val: VmValue) {
        unsafe { &mut *self.modules.table.get() }.insert(id, val);
    }

    pub fn debug_session(&mut self) -> crate::debug::SharedDebug {
        Rc::clone(self.debug.get_or_insert_with(Default::default))
    }

    pub(crate) fn fork_for_task(&self) -> Self {
        Self {
            stack: crate::frame_store::FrameStore::new_for_task(),
            frames: crate::frame_stack::FrameStack::with_capacity(8),
            globals: Rc::clone(&self.globals),
            heap: self.heap.clone(),
            try_handlers: Vec::new(),
            modules: self.modules.fork_from(),
            settings: self.settings,
            engine: self.engine,
            open_upvalues: Vec::new(),
            detached_upvalues: Vec::new(),
            pending_constructors: Vec::new(),
            core_cache: Default::default(),
            member_cache: super::ops::interface::MemberCache::new(),
            worker_entry: Rc::clone(&self.worker_entry),
            enum_templates: rustc_hash::FxHashMap::default(),
            pending_setters: Vec::new(),
            vm_suspend: None,
            task_output: None,
            profile: self.profile.fork_from(),
            jit: self.jit.fork_from(),
            str_ranges: Vec::new(),
            str_parts: Vec::new(),
            json_shapes: Vec::new(),
            json_hints: Vec::new(),
            json_scratch: Default::default(),
            declared_objects: Default::default(),
            resources: Rc::clone(&self.resources),
            running_generators: Vec::new(),
            capabilities: Rc::clone(&self.capabilities),
            print_silent: self.print_silent,
            fs_root: self.fs_root.clone(),
            hashable_keys: Rc::clone(&self.hashable_keys),
            stage: Vec::new(),
            task_queue: Rc::clone(&self.task_queue),
            debug: self.debug.clone(),
        }
    }
}
