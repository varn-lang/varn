use crate::ssa::ir::{Block, BlockId, SsaVar, Value, ValueDef};
use crate::OptError;
use rustc_hash::{FxHashMap, FxHashSet};
use vn_tir::{BackendTy, TirModule, TirStmt};

pub(crate) type Result<T> = std::result::Result<T, OptError>;

#[derive(Clone, Copy)]
pub(crate) struct LoopCtx {
    pub(super) continue_target: BlockId,
    pub(super) break_target: BlockId,
    pub(super) try_depth: usize,
}

pub(crate) struct Builder<'m> {
    pub(super) tir: &'m TirModule,
    pub(super) function_values: Option<&'m crate::from_tir::function_values::FunctionValues>,
    pub(super) self_fn: Option<vn_tir::FnId>,
    pub(super) member_of: Option<std::sync::Arc<str>>,
    pub(super) defaulted: Vec<Option<vn_tir::BackendTy>>,
    pub(super) line_starts: Vec<u32>,
    pub(super) cur_line: u32,
    pub(super) mode: crate::from_tir::CompileMode,

    pub(super) blocks: Vec<Block>,
    pub(super) values: Vec<ValueDef>,
    pub(super) sealed: Vec<bool>,
    pub(super) terminated: Vec<bool>,
    pub(super) defs: FxHashMap<(SsaVar, BlockId), Value>,
    pub(super) var_ty: FxHashMap<SsaVar, BackendTy>,
    pub(super) incomplete_phis: FxHashMap<BlockId, Vec<(SsaVar, Value)>>,
    pub(super) loops: Vec<LoopCtx>,
    pub(super) try_depth: usize,
    pub(super) recoveries: Vec<super::recovery::Recovery>,
    pub(super) declared: FxHashMap<SsaVar, BackendTy>,
    pub(super) pinned: FxHashSet<SsaVar>,
    pub(super) next_synthetic: u32,
    pub(super) current: BlockId,
    pub(super) inlining: Vec<InlineFrame>,
    pub(super) inline_serial: u32,
    pub(super) known_closures: FxHashMap<SsaVar, KnownClosure>,
    pub(super) inline_scopes: Vec<vn_types::chunk::InlineScope>,
    pub(super) inline_scope_stack: Vec<u32>,
    pub(super) call_shapes: Vec<vn_types::mir::CallShape>,
}

pub(super) struct InlineFrame {
    pub(super) func: vn_tir::FnId,
    pub(super) params: Vec<Value>,
    pub(super) this: Option<Value>,
    pub(super) body: Option<InlineBody>,
    pub(super) captures: Option<Captures>,
}

pub(super) enum Captures {
    Declared(Vec<vn_tir::TirUpvalue>),
    HeldBy(Value),
}

#[derive(Clone)]
pub(super) struct KnownClosure {
    pub(super) func: vn_tir::FnId,
    pub(super) upvalues: Vec<vn_tir::TirUpvalue>,
}

pub(super) struct InlineBody {
    pub(super) base: u32,
    pub(super) param_base: u32,
    pub(super) exit: BlockId,
    pub(super) result: SsaVar,
    pub(super) ret_ty: BackendTy,
}

impl<'m> Builder<'m> {
    pub(super) fn with_pinned(
        tir: &'m TirModule,
        pinned: FxHashSet<SsaVar>,
        lines: &[u32],
    ) -> Self {
        let mut b = Builder {
            tir,
            function_values: None,
            self_fn: None,
            member_of: None,
            defaulted: Vec::new(),
            line_starts: lines.to_vec(),
            cur_line: 1,
            mode: crate::from_tir::CompileMode::Optimized,
            blocks: Vec::new(),
            values: Vec::new(),
            sealed: Vec::new(),
            terminated: Vec::new(),
            defs: FxHashMap::default(),
            var_ty: FxHashMap::default(),
            incomplete_phis: FxHashMap::default(),
            loops: Vec::new(),
            try_depth: 0,
            recoveries: Vec::new(),
            declared: FxHashMap::default(),
            pinned,
            next_synthetic: 0,
            current: BlockId(0),
            inlining: Vec::new(),
            inline_serial: 0,
            known_closures: FxHashMap::default(),
            inline_scopes: Vec::new(),
            inline_scope_stack: Vec::new(),
            call_shapes: Vec::new(),
        };
        let entry = b.new_block();
        b.sealed[entry.0 as usize] = true;
        b.current = entry;
        b
    }

    fn runs_a_fast_path(&self) -> bool {
        self.inlining
            .last()
            .is_some_and(|frame| self.is_fast_path(frame.func))
    }

    fn is_fast_path(&self, func: vn_tir::FnId) -> bool {
        self.tir.enum_fast_paths.values().any(|&at| at == func)
    }

    pub(super) fn push_inline(&mut self, frame: InlineFrame) {
        if self.is_fast_path(frame.func) {
            self.inlining.push(frame);
            return;
        }
        let function = self
            .tir
            .function(frame.func)
            .map_or_else(String::new, |f| f.name.to_string());
        self.inline_scopes.push(vn_types::chunk::InlineScope {
            function: function.into(),
            parent: self.current_inline_scope(),
            call_line: self.cur_line,
        });
        self.inline_scope_stack
            .push(self.inline_scopes.len() as u32);
        self.inlining.push(frame);
    }

    pub(super) fn pop_inline(&mut self) -> Option<InlineFrame> {
        if self.runs_a_fast_path() {
            return self.inlining.pop();
        }
        if let Some(scope) = self.inline_scope_stack.pop() {
            self.cur_line = self.inline_scopes[scope as usize - 1].call_line;
        }
        self.inlining.pop()
    }

    pub(super) fn current_inline_scope(&self) -> u32 {
        self.inline_scope_stack.last().copied().unwrap_or(0)
    }

    pub(super) fn line_of(&self, offset: u32) -> u32 {
        self.line_starts.partition_point(|&s| s <= offset) as u32
    }

    pub(super) fn set_line_at(&mut self, offset: u32) {
        if !self.runs_a_fast_path() {
            self.cur_line = self.line_of(offset);
        }
    }

    pub(super) fn loop_body_pinned(&self, body: &[TirStmt]) -> Vec<SsaVar> {
        fn walk(stmts: &[TirStmt], pinned: &FxHashSet<SsaVar>, base: u32, out: &mut Vec<SsaVar>) {
            for s in stmts {
                for nested in vn_tir::children::seq_bodies(s) {
                    walk(nested, pinned, base, out);
                }
                match s {
                    TirStmt::Let { local, .. } => {
                        let v = SsaVar::Local(local.0 + base);
                        if pinned.contains(&v) && !out.contains(&v) {
                            out.push(v);
                        }
                    }
                    TirStmt::If {
                        then_body,
                        else_body,
                        ..
                    } => {
                        walk(then_body, pinned, base, out);
                        walk(else_body, pinned, base, out);
                    }
                    TirStmt::Try {
                        body, catch_body, ..
                    } => {
                        walk(body, pinned, base, out);
                        walk(catch_body, pinned, base, out);
                    }
                    TirStmt::Expr(_)
                    | TirStmt::Return(_)
                    | TirStmt::Loop { .. }
                    | TirStmt::Break
                    | TirStmt::NoMatch(_)
                    | TirStmt::Continue
                    | TirStmt::Throw(_)
                    | TirStmt::BuildClass(_) => {}
                }
            }
        }
        let mut out = Vec::new();
        let base = self
            .inlining
            .last()
            .and_then(|f| f.body.as_ref())
            .map_or(0, |b| b.base);
        walk(body, &self.pinned, base, &mut out);
        out
    }
}
