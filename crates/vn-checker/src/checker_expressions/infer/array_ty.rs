use super::Checker;
use crate::checker::recorder::Recorder;
use crate::checker_expressions::check::calls::Supplied;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn infer_array(
        &mut self,
        rec: &mut Recorder,
        expr: vn_core::ast::ExprId,
        elements: &[vn_core::ast::ArrayEl],
        bind: &BindResult,
    ) -> Type {
        let mut elem_tys = Vec::new();
        let mut written: Vec<(vn_core::ast::ExprId, Type)> = Vec::new();
        let mut holds_dynamic = false;
        let element_expected = self.expected_for(expr).and_then(|expected| {
            let element = expected
                .non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table))
                .get_array_element_type(&self.ty_table);
            (!element.is_error()).then_some(element)
        });
        for el in elements {
            match el {
                vn_core::ast::ArrayEl::Expr(e) => {
                    let nested_sequence = matches!(
                        self.ast_arena.expr(*e).kind,
                        vn_core::ast::ExprKind::Array { .. }
                    );
                    let ty = match element_expected {
                        Some(expected) if nested_sequence => {
                            self.infer_expecting(rec, *e, expected, bind)
                        }
                        Some(_) | None => self.infer_type(rec, *e, bind),
                    };
                    if ty.is_unknown() {
                        holds_dynamic = true;
                    } else if !ty.is_error() {
                        written.push((*e, ty));
                    }
                }
                vn_core::ast::ArrayEl::Spread(e) => {
                    let source = vn_core::ast::Arg::Spread(*e);
                    let spread: Vec<Type> = match self.infer_arg_type(rec, &source, bind) {
                        Ok(Supplied::Each(items)) => items,
                        Ok(Supplied::Some(_, Some(element))) => vec![element],
                        Ok(Supplied::One(_) | Supplied::Some(_, None)) | Err(_) => Vec::new(),
                    };
                    for item in spread {
                        if item.is_unknown() {
                            holds_dynamic = true;
                        } else if !item.is_error() {
                            elem_tys.push(item);
                        }
                    }
                }
                vn_core::ast::ArrayEl::Hole => {}
            }
        }
        self.settle_literal_siblings(rec, &mut written);
        elem_tys.extend(written.into_iter().map(|(_, ty)| ty));
        if holds_dynamic && !elem_tys.is_empty() {
            return Type::array(
                Type::Unknown,
                &mut *std::sync::Arc::make_mut(&mut self.ty_table),
            );
        }
        if elem_tys.is_empty() {
            if let Some(expected) = self.expected_for(expr) {
                let non_null =
                    expected.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
                if let vn_core::TypeKind::Array(inner) = self.ty_table.get(non_null.0) {
                    Type::array(
                        Type::resolved(inner),
                        &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                    )
                } else {
                    Type::array(
                        Type::Unknown,
                        &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                    )
                }
            } else {
                Type::array(
                    Type::Unknown,
                    &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                )
            }
        } else {
            let first = elem_tys[0];
            if elem_tys.iter().all(|t| t == &first) {
                Type::array(first, &mut *std::sync::Arc::make_mut(&mut self.ty_table))
            } else {
                let unioned =
                    Type::union(elem_tys, &mut *std::sync::Arc::make_mut(&mut self.ty_table));
                Type::array(unioned, &mut *std::sync::Arc::make_mut(&mut self.ty_table))
            }
        }
    }

    pub(crate) fn infer_tuple(
        &mut self,
        rec: &mut Recorder,
        elements: &[vn_core::ast::ArrayEl],
        slots: Option<&[Type]>,
        bind: &BindResult,
    ) -> Type {
        let mut elem_tys: Vec<Type> = Vec::with_capacity(elements.len());
        for (index, element) in elements.iter().enumerate() {
            let vn_core::ast::ArrayEl::Expr(e) = element else {
                continue;
            };
            let slot = slots.and_then(|slots| slots.get(index).copied());
            let nested_sequence = matches!(
                self.ast_arena.expr(*e).kind,
                vn_core::ast::ExprKind::Array { .. }
            );
            let ty = match slot {
                Some(slot) if nested_sequence => self.infer_expecting(rec, *e, slot, bind),
                Some(_) | None => self.infer_type(rec, *e, bind),
            };
            let ty = self.settle_against_expected(rec, slot, *e, ty, bind);
            elem_tys.push(ty);
        }
        let ids: Vec<vn_sem::types::CheckerTyId> = elem_tys.iter().map(|t| t.0).collect();
        let list = std::sync::Arc::make_mut(&mut self.ty_table).intern_list(&ids);
        Type::resolved(
            std::sync::Arc::make_mut(&mut self.ty_table).intern(vn_core::TypeKind::Tuple(list)),
        )
    }

    pub(super) fn infer_match(
        &mut self,
        rec: &mut Recorder,
        subject: vn_core::ast::ExprId,
        cases: &[vn_core::ast::MatchCase],
        arena: &vn_core::ast::AstArena,
        bind: &BindResult,
    ) -> Type {
        let arm_scopes = bind.match_arm_scopes.get(&subject.index());
        let mut tys = Vec::new();
        let mut written: Vec<(vn_core::ast::ExprId, Type)> = Vec::new();
        for (i, case) in cases.iter().enumerate() {
            match &case.body {
                vn_core::ast::MatchBody::Expr(e) => {
                    let saved_scope = self.cursor.current_scope;
                    if let Some(&scope) = arm_scopes.and_then(|s| s.get(i)) {
                        self.cursor.current_scope = scope;
                    }
                    let narrowings = self.match_arm_narrowings(rec, subject, case, bind);
                    let mut ty = Type::Error;
                    self.with_narrowings(&narrowings, |checker| {
                        ty = checker.infer_type(rec, *e, bind);
                    });
                    self.cursor.current_scope = saved_scope;
                    let expected = self.cursor.expected_type;
                    ty = self.settle_against_expected(rec, expected, *e, ty, bind);
                    written.push((*e, ty));
                }
                vn_core::ast::MatchBody::Block(stmt) => {
                    if !vn_core::ast::can_complete_normally(*stmt, arena) {
                        tys.push(Type::Never);
                    } else {
                        tys.push(Type::Void);
                    }
                }
            }
        }
        self.settle_literal_siblings(rec, &mut written);
        tys.extend(written.into_iter().map(|(_, ty)| ty));
        let non_never: Vec<Type> = tys.iter().filter(|t| !t.is_never()).cloned().collect();
        if non_never.is_empty() {
            if tys.is_empty() {
                Type::Error
            } else {
                Type::Never
            }
        } else if non_never.len() == 1 {
            non_never.into_iter().next().unwrap_or(Type::Never)
        } else {
            Type::union(
                non_never,
                &mut *std::sync::Arc::make_mut(&mut self.ty_table),
            )
        }
    }
}
