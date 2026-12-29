use super::context::FnEmitter;
use super::small_utils::prop_key_name;
use crate::ty::lower_type;
use std::sync::Arc;
use vn_core::ast::{ArrayEl, ExprId, ObjectProp};
use vn_tir::{
    BackendTy, Resolution, Span, TirArg, TirArrayEl, TirExpr, TirExprKind, TirObjectEntry, TirStmt,
};
mod with;

impl<'a> FnEmitter<'a> {
    pub(super) fn spread_to_array(
        &mut self,
        source_id: ExprId,
        source: TirExpr,
        span: Span,
    ) -> TirExpr {
        let Some(key) = self
            .m
            .desugar
            .spread_methods
            .get(&source_id.index())
            .copied()
        else {
            return source;
        };
        let elem = match source.ty.non_nullable(self.tt) {
            BackendTy::Map(key, value) => {
                let (key, value) = (self.tt.get(key), self.tt.get(value));
                BackendTy::Tuple(self.tt.intern_list(&[key, value]))
            }
            BackendTy::Set(inner) => self.tt.get(inner),
            BackendTy::Str => BackendTy::Char,
            BackendTy::Range(inner) => self.tt.get(inner),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(..)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => return source,
        };
        let ty = BackendTy::Array(self.tt.intern(elem), vn_tir::Elements::Covariant);
        self.member_call(source, Arc::from(key.name()), vec![], ty, None, None, span)
    }

    pub(super) fn lower_array(
        &mut self,
        elements: &[ArrayEl],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let els = elements
            .iter()
            .map(|el| match el {
                ArrayEl::Expr(e) => TirArrayEl::Expr(self.lower_expr(*e)),
                ArrayEl::Spread(e) => {
                    let source = self.lower_expr(*e);
                    TirArrayEl::Spread(self.spread_to_array(*e, source, span))
                }
                ArrayEl::Hole => TirArrayEl::Hole,
            })
            .collect();
        TirExpr {
            kind: TirExprKind::ArrayLit(els),
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_tuple(
        &mut self,
        elements: &[ArrayEl],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let xs = elements
            .iter()
            .filter_map(|el| match el {
                ArrayEl::Expr(e) => Some(self.lower_expr(*e)),
                ArrayEl::Spread(_) | ArrayEl::Hole => None,
            })
            .collect();
        TirExpr {
            kind: TirExprKind::TupleLit(xs),
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_object(
        &mut self,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if let Some(built) = self.lower_struct_literal(properties, ty, span) {
            return built;
        }
        let mut entries: Vec<TirObjectEntry> = Vec::new();
        for p in properties {
            match p {
                ObjectProp::Property { key, value, .. } => {
                    if let Some(name) = prop_key_name(key) {
                        let value = self.lower_expr(*value);
                        entries.push(TirObjectEntry { name, value });
                    }
                }
                ObjectProp::Spread { argument, .. } => {
                    let fields = self
                        .m
                        .desugar
                        .spread_fields
                        .get(&argument.index())
                        .cloned()
                        .unwrap_or_else(|| unreachable!("the checker types every spread"));
                    self.spread_declared(&mut entries, *argument, &fields, span);
                }
            }
        }
        self.null_omitted_fields(&mut entries, ty, span);
        TirExpr {
            kind: TirExprKind::ObjectLit { entries },
            ty,
            res: Resolution::None,
            span,
        }
    }

    fn spread_declared(
        &mut self,
        entries: &mut Vec<TirObjectEntry>,
        argument: ExprId,
        fields: &[(Arc<str>, vn_sem::types::Type)],
        span: Span,
    ) {
        for entry in entries.iter_mut() {
            entry.value = self.hoist(entry.value.clone());
        }
        let source = self.lower_expr(argument);
        let source = self.pin(source);
        for read in self.read_fields(&source, fields, span) {
            match entries.iter_mut().find(|entry| entry.name == read.name) {
                Some(replaced) => replaced.value = read.value,
                None => entries.push(read),
            }
        }
    }

    fn read_fields(
        &mut self,
        source: &TirExpr,
        fields: &[(Arc<str>, vn_sem::types::Type)],
        span: Span,
    ) -> Vec<TirObjectEntry> {
        fields
            .iter()
            .map(|(name, checked)| {
                let ty = self.lowered(checked);
                TirObjectEntry {
                    name: name.clone(),
                    value: self.field_access(source.clone(), name.clone(), ty, span),
                }
            })
            .collect()
    }

    fn lowered(&mut self, checked: &vn_sem::types::Type) -> BackendTy {
        lower_type(
            checked,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        )
    }

    pub(super) fn remaining_fields(&mut self, source: &TirExpr, rest_offset: u32) -> TirExpr {
        let rest = self
            .m
            .desugar
            .rest_fields
            .get(&rest_offset)
            .cloned()
            .unwrap_or_else(|| unreachable!("the checker types every object rest"));
        let entries = self.read_fields(source, &rest.fields, source.span);
        TirExpr {
            kind: TirExprKind::ObjectLit { entries },
            ty: self.lowered(&rest.ty),
            res: Resolution::None,
            span: source.span,
        }
    }

    fn null_omitted_fields(
        &mut self,
        entries: &mut Vec<TirObjectEntry>,
        ty: BackendTy,
        span: Span,
    ) {
        let BackendTy::Record(shape) = ty else {
            return;
        };
        let omitted: Vec<(Arc<str>, BackendTy)> = self
            .tt
            .get_shape(shape)
            .iter()
            .filter(|field| !entries.iter().any(|entry| entry.name == field.name))
            .map(|field| (field.name.clone(), field.ty))
            .collect();
        for (name, ty) in omitted {
            entries.push(TirObjectEntry {
                name,
                value: TirExpr {
                    kind: TirExprKind::NullLit,
                    ty,
                    res: Resolution::None,
                    span,
                },
            });
        }
    }

    fn lower_struct_literal(
        &mut self,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let BackendTy::Class(class, _) = ty else {
            return None;
        };
        let info = self.m.classes.get(class.0 as usize)?;
        if !info.layout.is_value {
            return None;
        }
        let fields: Vec<(Arc<str>, BackendTy)> =
            info.fields.iter().map(|f| (f.name.clone(), f.ty)).collect();
        let mut named: Vec<(Arc<str>, TirExpr)> = properties
            .iter()
            .filter_map(|p| match p {
                ObjectProp::Property { key, value, .. } => {
                    prop_key_name(key).map(|name| (name, *value))
                }
                ObjectProp::Spread { .. } => {
                    unreachable!("the checker rejects a spread in a struct literal")
                }
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(name, value)| (name, self.lower_expr(value)))
            .collect();
        let in_order = named.iter().map(|(n, _)| n).eq(fields
            .iter()
            .map(|(field, _)| field)
            .filter(|field| named.iter().any(|(n, _)| n == *field)));
        if !in_order {
            named = named
                .into_iter()
                .map(|(name, value)| (name, self.pin(value)))
                .collect();
        }
        let args = fields
            .into_iter()
            .map(|(field, field_ty)| {
                let value = match named.iter().position(|(n, _)| *n == field) {
                    Some(at) => named.swap_remove(at).1,
                    None => TirExpr {
                        kind: TirExprKind::NullLit,
                        ty: BackendTy::Nullable(self.tt.intern(field_ty)),
                        res: Resolution::None,
                        span,
                    },
                };
                vn_tir::TirArg::Expr(value)
            })
            .collect();
        self.m.constructed.borrow_mut().insert(class.0);
        Some(TirExpr {
            kind: TirExprKind::New {
                class,
                type_args: self.class_type_args(ty),
                args,
            },
            ty,
            res: Resolution::None,
            span,
        })
    }

    fn class_type_args(&self, ty: BackendTy) -> Vec<BackendTy> {
        match ty.non_nullable(self.tt) {
            BackendTy::Class(_, args) if args != vn_tir::TyListId::NONE => {
                self.tt.get_list(args).to_vec()
            }
            BackendTy::Literal(_)
            | BackendTy::Unique(..)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::ClassObject(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => Vec::new(),
        }
    }
}
