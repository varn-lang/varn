use super::context::{FnEmitter, ModuleCtx};
use crate::ty::lower_type;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, ExprId, ExprKind};
use vn_sem::output::TypeEntry;
use vn_tir::{
    BackendTy, ClassId, EnumId, LocalId, Resolution, Span, TirBinding, TirExpr, TirExprKind,
    TirFunction, TirSlot, TirStmt, TyTable,
};

impl<'a> FnEmitter<'a> {
    pub fn new(
        ast_arena: &'a AstArena,
        expr_table: &'a FxHashMap<AstId, TypeEntry>,
        tt: &'a mut TyTable,
        m: ModuleCtx<'a>,
        out_closures: &'a mut Vec<TirFunction>,
        closure_base: u32,
        params: Vec<Arc<str>>,
    ) -> Self {
        FnEmitter {
            ast_arena,
            expr_table,
            tt,
            m,
            out_closures,
            closure_base,
            locals: Vec::new(),
            bindings: Vec::new(),
            scope_marks: Vec::new(),
            cursor: 0,
            scopes: vec![FxHashMap::default()],
            params,
            this_class: None,
            this_enum: None,
            this_value: None,
            lexical_this: false,
            home_class: None,
            namespace: None,
            not_yet_bound: FxHashSet::default(),
            top_level: false,
            saw_await: false,
            outer_names: FxHashSet::default(),
            captures: Vec::new(),
            captured_locals: FxHashSet::default(),
            pending: Vec::new(),
            return_ty: BackendTy::Void,
            yield_ty: BackendTy::Void,
            disposables: Vec::new(),
            place_target: false,
            type_scope: None,
        }
    }

    pub fn expect_results(&mut self, declared: BackendTy, is_async: bool, is_generator: bool) {
        if is_generator {
            self.yield_ty = match declared {
                BackendTy::Class(_, args) => {
                    self.tt.get_list(args).first().copied().unwrap_or(declared)
                }
                other @ BackendTy::GeneratorCursor(_)
                | other @ BackendTy::AsyncGeneratorCursor(_)
                | other @ BackendTy::Unique(..)
                | other @ BackendTy::Literal(_)
                | other @ BackendTy::Num(_)
                | other @ BackendTy::Bool
                | other @ BackendTy::Char
                | other @ BackendTy::Str
                | other @ BackendTy::Bytes
                | other @ BackendTy::Decimal
                | other @ BackendTy::BigInt
                | other @ BackendTy::Array(..)
                | other @ BackendTy::Map(..)
                | other @ BackendTy::Set(_)
                | other @ BackendTy::Range(_)
                | other @ BackendTy::Task(_)
                | other @ BackendTy::ClassObject(_)
                | other @ BackendTy::TaskHandle(_)
                | other @ BackendTy::Tuple(_)
                | other @ BackendTy::Record(_)
                | other @ BackendTy::Enum(..)
                | other @ BackendTy::Fn(_)
                | other @ BackendTy::Nullable(_)
                | other @ BackendTy::Void
                | other @ BackendTy::Never
                | other @ BackendTy::Dynamic(_) => other,
            };
        } else if is_async {
            self.return_ty = match declared {
                BackendTy::Task(result) => self.tt.get(result),
                other @ BackendTy::Unique(..)
                | other @ BackendTy::Literal(_)
                | other @ BackendTy::Num(_)
                | other @ BackendTy::Bool
                | other @ BackendTy::Char
                | other @ BackendTy::Str
                | other @ BackendTy::Bytes
                | other @ BackendTy::Decimal
                | other @ BackendTy::BigInt
                | other @ BackendTy::Array(..)
                | other @ BackendTy::Map(..)
                | other @ BackendTy::Set(_)
                | other @ BackendTy::Range(_)
                | other @ BackendTy::GeneratorCursor(_)
                | other @ BackendTy::AsyncGeneratorCursor(_)
                | other @ BackendTy::ClassObject(_)
                | other @ BackendTy::TaskHandle(_)
                | other @ BackendTy::Tuple(_)
                | other @ BackendTy::Class(..)
                | other @ BackendTy::Record(_)
                | other @ BackendTy::Enum(..)
                | other @ BackendTy::Fn(_)
                | other @ BackendTy::Nullable(_)
                | other @ BackendTy::Void
                | other @ BackendTy::Never
                | other @ BackendTy::Dynamic(_) => other,
            };
        } else {
            self.return_ty = declared;
        }
    }

    pub(super) fn at_module_scope(&self) -> bool {
        self.top_level && self.scopes.len() == 1
    }

    pub(super) fn open_scope(&mut self) {
        self.scopes.push(FxHashMap::default());
        self.scope_marks.push(self.bindings.len());
    }

    pub(super) fn close_scope(&mut self, end: u32) {
        self.scopes.pop();
        let mark = self.scope_marks.pop().unwrap_or(0);
        for binding in &mut self.bindings[mark..] {
            if binding.visible.end == u32::MAX {
                binding.visible.end = end;
            }
        }
    }

    pub(crate) fn take_frame(&mut self) -> (Vec<BackendTy>, Vec<TirBinding>) {
        let captures = self
            .captures
            .iter()
            .enumerate()
            .map(|(index, name)| TirBinding {
                name: name.clone(),
                slot: TirSlot::Capture(index as u32),
                visible: Span {
                    start: 0,
                    end: u32::MAX,
                },
            });
        let params = self
            .params
            .iter()
            .enumerate()
            .map(|(index, name)| TirBinding {
                name: name.clone(),
                slot: TirSlot::Param(index as u32),
                visible: Span {
                    start: 0,
                    end: u32::MAX,
                },
            });
        let mut bindings: Vec<TirBinding> = captures.chain(params).collect();
        bindings.append(&mut self.bindings);
        (std::mem::take(&mut self.locals), bindings)
    }

    pub(super) fn fresh_local(&mut self, ty: BackendTy) -> LocalId {
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(ty);
        id
    }

    pub(super) fn lower_expr(&mut self, e: ExprId) -> TirExpr {
        self.lower_expr_binding(e, true)
    }

    pub(super) fn lower_callee(&mut self, e: ExprId) -> TirExpr {
        self.lower_expr_binding(e, false)
    }

    fn lower_expr_binding(&mut self, e: ExprId, as_value: bool) -> TirExpr {
        let outer = std::mem::take(&mut self.pending);
        let value = self.lower_expr_node(e);
        let value = if as_value {
            self.bind_value_type_args(e, value)
        } else {
            value
        };
        let stmts = std::mem::replace(&mut self.pending, outer);
        if stmts.is_empty() {
            return value;
        }
        TirExpr {
            ty: value.ty,
            span: value.span,
            res: Resolution::None,
            kind: TirExprKind::Seq {
                stmts,
                value: Box::new(value),
            },
        }
    }

    pub(super) fn has_own_this(&self) -> bool {
        !self.lexical_this && (self.this_enum.is_some() || self.this_class.is_some())
    }

    pub(super) fn this_var(&mut self, span: Span) -> TirExpr {
        let ty = self
            .this_enum
            .map(BackendTy::enumeration)
            .or_else(|| self.this_class.map(BackendTy::class))
            .or(self.this_value)
            .unwrap_or_else(|| unreachable!("the checker types every expression"));
        let res = if self.lexical_this {
            self.resolve_name(vn_core::TokenKind::This.as_str())
        } else {
            Resolution::None
        };
        TirExpr {
            kind: TirExprKind::Var,
            ty,
            res,
            span,
        }
    }

    pub fn with_this(mut self, class: ClassId) -> Self {
        self.this_class = Some(class);
        self.home_class = Some(class);
        self.namespace = crate::namespace_scope::enclosing(self.m.classes.get(class.0 as usize));
        self
    }

    pub fn with_this_value(mut self, ty: BackendTy) -> Self {
        self.this_value = Some(ty);
        self
    }

    pub fn with_this_enum(mut self, enum_id: EnumId) -> Self {
        self.this_enum = Some(enum_id);
        let owner = self.m.enums.get(enum_id.0 as usize).map(|info| &info.name);
        self.namespace = owner
            .and_then(|name| name.rsplit_once("::"))
            .map(|(outer, _)| Arc::from(outer));
        self
    }

    pub fn into_top_level(mut self) -> Self {
        self.top_level = true;
        self
    }

    pub fn saw_await(&self) -> bool {
        self.saw_await
    }

    pub fn lower_outer_expr(&mut self, e: ExprId) -> (Vec<TirStmt>, TirExpr) {
        let x = self.lower_expr(e);
        (std::mem::take(&mut self.pending), x)
    }

    pub fn lower_expression(&mut self, e: ExprId) -> TirExpr {
        self.lower_expr(e)
    }

    pub fn take_pending(&mut self) -> Vec<TirStmt> {
        std::mem::take(&mut self.pending)
    }

    pub(super) fn expr_ty(&mut self, e: ExprId) -> BackendTy {
        let names = self.m.names;
        let table = self.m.checker_table;
        let interner = self.m.interner;
        match self.expr_table.get(&e.index()) {
            Some(entry) => lower_type(&entry.ty, table, interner, self.tt, names),
            None => literal_ty(&self.ast_arena.expr(e).kind)
                .unwrap_or_else(|| unreachable!("the checker types every expression")),
        }
    }
}

fn literal_ty(kind: &ExprKind) -> Option<BackendTy> {
    if matches!(kind, ExprKind::IntLiteral { .. }) {
        Some(BackendTy::INT)
    } else if matches!(kind, ExprKind::FloatLiteral { .. }) {
        Some(BackendTy::FLOAT)
    } else if matches!(kind, ExprKind::BoolLiteral { .. }) {
        Some(BackendTy::Bool)
    } else if matches!(kind, ExprKind::StrLiteral { .. }) {
        Some(BackendTy::Str)
    } else if matches!(kind, ExprKind::CharLiteral { .. }) {
        Some(BackendTy::Char)
    } else if matches!(kind, ExprKind::NullLiteral) {
        Some(crate::ty::NULL_TY)
    } else {
        None
    }
}
