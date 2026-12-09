use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn is_index_access(
        &mut self,
        rec: &mut Recorder,
        member: ExprId,
        bind: &BindResult,
    ) -> bool {
        let ExprKind::Member {
            object,
            property,
            computed: true,
            ..
        } = &self.ast_arena.expr(member).kind
        else {
            return false;
        };
        let (object, property) = (*object, *property);
        let ExprKind::StrLiteral { value } = &self.ast_arena.expr(property).kind else {
            return true;
        };
        if vn_core::identifier::is_member_name(value) {
            return true;
        }
        let object_ty = self.infer_type(rec, object, bind);
        let owner = object_ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let keyed = owner.keyed_collection(&self.ty_table).is_some()
            || owner.builtin_of(&self.ty_table) == Some(vn_core::BuiltinType::Bytes);
        if keyed || !self.member_exists_cached(&owner, value, bind) {
            return true;
        }
        rec.desugar.keyed_members.insert(member.index());
        false
    }

    pub(crate) fn property_name(&self, property: ExprId, bind: &BindResult) -> Option<String> {
        let kind = &self.ast_arena.expr(property).kind;
        if let ExprKind::Identifier { name } = kind {
            Some(bind.interner.resolve(*name).to_string())
        } else if let ExprKind::StrLiteral { value } = kind {
            Some(value.clone())
        } else {
            None
        }
    }

    pub(super) fn check_member_index(
        &mut self,
        rec: &mut Recorder,
        object: ExprId,
        property: ExprId,
        property_range: SourceRange,
        bind: &BindResult,
    ) {
        if matches!(self.ast_arena.expr(property).kind, ExprKind::Range { .. }) {
            self.check_expr(rec, property, bind);
            return;
        }
        let obj_ty = self.infer_type(rec, object, bind);
        let check_ty = obj_ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let check_kind = self.ty_table.get(check_ty.0);
        let builtin = check_ty.builtin_of(&self.ty_table);
        let positional = matches!(
            check_kind,
            TypeKind::Array(_) | TypeKind::Primitive(vn_core::LangPrimitive::Str)
        ) || builtin == Some(vn_core::BuiltinType::Bytes);
        let mut index_nodes = Vec::new();
        if positional
            && let Some(at) = vn_sem::types::numeric_literal::const_int_literal(
                self.ast_arena,
                property,
                &mut index_nodes,
            )
            && at < 0
        {
            self.emit(
                Diagnostic::error(
                    ErrorCode::ConstantIntegerFault,
                    format!(
                        "index {at} is negative: positions start at 0, and `length - 1` is the last one"
                    ),
                )
                .with_range(property_range),
            );
        }
        let key_expected = match check_kind {
            TypeKind::Generic(_, args, _)
                if check_ty.keyed_collection(&self.ty_table).is_some() =>
            {
                let arg_ids = self.ty_table.get_list(args).to_vec();
                if arg_ids.len() == 2 {
                    Some(Type::resolved(arg_ids[0]))
                } else {
                    None
                }
            }
            TypeKind::Array(_) => Some(Type::Int),
            TypeKind::Generic(..) if check_ty.sequence_element(&self.ty_table).is_some() => {
                Some(Type::Int)
            }
            TypeKind::Named(..) if builtin == Some(vn_core::BuiltinType::Bytes) => Some(Type::Int),
            TypeKind::Generic(..) | TypeKind::Named(..)
                if builtin == Some(vn_core::BuiltinType::Range) =>
            {
                Some(Type::Int)
            }
            TypeKind::Tuple(slots) => {
                let arity = self.ty_table.get_list(slots).len();
                let mut nodes = Vec::new();
                if let Some(value) = vn_sem::types::numeric_literal::const_int_literal(
                    self.ast_arena,
                    property,
                    &mut nodes,
                ) && usize::try_from(value).map_or(true, |at| at >= arity)
                {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::TupleIndexOutOfBounds,
                            format!(
                                "tuple index {value} is out of bounds: '{}' has {arity} elements",
                                check_ty.display(&self.ty_table, &bind.interner)
                            ),
                        )
                        .with_range(property_range),
                    );
                }
                Some(Type::Int)
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Union(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        };
        if let Some(expected_k) = key_expected {
            self.with_expected(Some(expected_k), |c| c.check_expr(rec, property, bind));
            let actual_k = self.infer_type(rec, property, bind);
            let is_range_slice = (check_ty.sequence_element(&self.ty_table).is_some()
                || matches!(check_kind, TypeKind::Primitive(vn_core::LangPrimitive::Str))
                || builtin == Some(vn_core::BuiltinType::Bytes))
                && actual_k.is_range(&self.ty_table);
            if !actual_k.is_error()
                && !self.reject_dynamic_operand(&actual_k, "index with", property_range)
                && !is_range_slice
                && !self.types_compatible_cached(&expected_k, &actual_k, Some(bind))
            {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!(
                            "type mismatch: index key is '{}', expected '{}'",
                            actual_k.display(&self.ty_table, &bind.interner),
                            expected_k.display(&self.ty_table, &bind.interner)
                        ),
                    )
                    .with_range(property_range),
                );
            }
        } else if matches!(
            check_kind,
            TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::Named(..)
                | TypeKind::Generic(..)
        ) {
            self.check_named_index(rec, property, &check_ty, property_range, bind);
        } else {
            self.check_expr(rec, property, bind);
            if matches!(check_kind, TypeKind::Primitive(vn_core::LangPrimitive::Str)) {
                let key = self.infer_type(rec, property, bind);
                if !key.is_error()
                    && !self.reject_dynamic_operand(&key, "index with", property_range)
                    && !key.is_range(&self.ty_table)
                    && !self.types_compatible_cached(&Type::Int, &key, Some(bind))
                {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::TypeMismatch,
                            format!(
                                "type mismatch: index key is '{}', expected 'int'",
                                key.display(&self.ty_table, &bind.interner)
                            ),
                        )
                        .with_range(property_range),
                    );
                }
            }
            let not_indexable = match check_kind {
                TypeKind::Union(_) | TypeKind::Fn(_) | TypeKind::Unique(..) => true,
                TypeKind::Primitive(p) => !matches!(
                    p,
                    vn_core::LangPrimitive::Str
                        | vn_core::LangPrimitive::Dynamic
                        | vn_core::LangPrimitive::Error
                ),
                TypeKind::Literal(_)
                | TypeKind::This
                | TypeKind::Array(_)
                | TypeKind::Tuple(_)
                | TypeKind::Named(..)
                | TypeKind::Generic(..)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => false,
            };
            if not_indexable {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::NotIndexable,
                        format!(
                            "'{}' cannot be indexed: narrow it to an array, tuple, Map or object type first",
                            check_ty.display(&self.ty_table, &bind.interner)
                        ),
                    )
                    .with_range(property_range),
                );
            }
        }
    }

    fn check_named_index(
        &mut self,
        rec: &mut Recorder,
        property: ExprId,
        owner: &Type,
        property_range: SourceRange,
        bind: &BindResult,
    ) {
        self.check_expr(rec, property, bind);
        let named = if let ExprKind::StrLiteral { value } = &self.ast_arena.expr(property).kind {
            Some(value.clone())
        } else {
            None
        };
        let hint = match named {
            Some(name) if self.member_exists_cached(owner, &name, bind) => {
                format!("read the member with `.{name}`")
            }
            Some(_) | None => "declare a Map for keys that are only known at runtime".to_string(),
        };
        let owner_s = owner.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::NotIndexable,
                format!("'{owner_s}' is not indexed by name: {hint}"),
            )
            .with_range(property_range),
        );
    }
}
