use super::members::resolve_extension;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::ExprId;
use vn_core::capability::{OperatorMethod, OperatorShape};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

pub(crate) struct ResolvedOperator {
    pub param: Option<Type>,

    pub result: Type,
    pub extension: Option<std::sync::Arc<str>>,
    pub receiver: Type,
}

impl Checker<'_> {
    pub(crate) fn resolve_operator(
        &mut self,
        recv: &Type,
        op: OperatorMethod,
        bind: &BindResult,
    ) -> Option<ResolvedOperator> {
        if !matches!(
            self.ty_table.get(recv.0),
            TypeKind::Named(..)
                | TypeKind::Generic(..)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
        ) {
            return None;
        }
        let (member, _) = self.find_member_info(recv, op.method, bind)?;
        let TypeKind::Fn(fid) = self.ty_table.get(member.0) else {
            return None;
        };
        let signature = self.ty_table.get_function(fid);
        let fn_ty = (
            signature.params.first().map(|p| Type::resolved(p.ty)),
            Type::resolved(signature.return_type),
        );
        let (param, ret) = fn_ty;
        if vn_sem::types::is_awaitable(&ret, &self.ty_table) {
            return None;
        }
        let result = match op.shape {
            OperatorShape::Value => ret,
            OperatorShape::CompareToZero(_) | OperatorShape::Equals | OperatorShape::NotEquals => {
                Type::Bool
            }
        };
        let extension = resolve_extension(
            self,
            vn_core::extension_names::ExtensionKind::Method,
            recv,
            op.method,
            bind,
        )
        .filter(|mangled| !bind.extensions.forwarded.contains(mangled));
        Some(ResolvedOperator {
            param,
            result,
            extension,
            receiver: *recv,
        })
    }

    pub(super) fn record_operator_type_args(
        &mut self,
        rec: &mut Recorder,
        key: vn_core::ast::AstId,
        resolved: &ResolvedOperator,
        bind: &BindResult,
    ) {
        if let Some(mangled) = &resolved.extension
            && let Some(received) = super::super::members::member_util::extension_site_args(
                self,
                bind,
                mangled,
                &resolved.receiver,
            )
        {
            rec.desugar.operator_type_args.insert(key, received);
        }
    }

    pub(super) fn check_binary_capability(
        &mut self,
        rec: &mut Recorder,
        op: vn_core::BinOp,
        left: ExprId,
        right: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) -> Option<ResolvedOperator> {
        let method = vn_core::capability::binary_operator_method(op)?;
        let l_ty = self.infer_type(rec, left, bind);
        let r_ty = self.infer_type(rec, right, bind);

        if matches!(
            method.shape,
            OperatorShape::Equals | OperatorShape::NotEquals
        ) && r_ty == Type::Null
        {
            return None;
        }
        let resolved = self.resolve_operator(&l_ty, method, bind)?;
        if let Some(param) = resolved.param
            && !self.value_fits(rec, &param, &r_ty, Some(right), Some(bind))
        {
            let recv_s = l_ty.display(&self.ty_table, &bind.interner);
            let param_s = param.display(&self.ty_table, &bind.interner);
            let arg_s = r_ty.display(&self.ty_table, &bind.interner);
            self.emit(
                    Diagnostic::error(
                        ErrorCode::InvalidTypeOperator,
                        format!(
                            "operator resolves to '{recv_s}.{}({param_s})', which does not accept '{arg_s}'",
                            method.method
                        ),
                    )
                    .with_range(range),
                );
        }
        Some(resolved)
    }

    pub(super) fn check_unary_capability(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        op: vn_core::ast::operators::UnaryOp,
        operand: ExprId,
        bind: &BindResult,
    ) -> bool {
        let Some(method) = vn_core::capability::unary_operator_method(op) else {
            return false;
        };
        let ty = self.infer_type(rec, operand, bind);
        if let Some(resolved) = self.resolve_operator(&ty, method, bind) {
            self.record_operator_type_args(rec, expr.index(), &resolved, bind);
            rec.desugar
                .operator_calls
                .insert(expr.index(), resolved.extension);
            return true;
        }
        false
    }

    pub(super) fn require_number(
        &mut self,
        rec: &mut Recorder,
        operand: ExprId,
        what: &str,
        bind: &BindResult,
    ) {
        self.require_one_of(
            rec,
            operand,
            what,
            bind,
            numeric_types(|_| true)
                .chain([vn_sem::types::Type::Decimal, vn_sem::types::Type::BigInt])
                .collect(),
            "a number",
        );
    }

    pub(super) fn require_signed(
        &mut self,
        rec: &mut Recorder,
        operand: ExprId,
        what: &str,
        bind: &BindResult,
    ) {
        self.require_one_of(
            rec,
            operand,
            what,
            bind,
            numeric_types(|kind| match kind {
                vn_core::NumKind::Int(width) => width.is_signed(),
                vn_core::NumKind::Float(_) => true,
            })
            .chain([vn_sem::types::Type::Decimal, vn_sem::types::Type::BigInt])
            .collect(),
            "a signed number",
        );
    }

    pub(super) fn require_int(
        &mut self,
        rec: &mut Recorder,
        operand: ExprId,
        what: &str,
        bind: &BindResult,
    ) {
        self.require_one_of(
            rec,
            operand,
            what,
            bind,
            numeric_types(|kind| kind.is_int()).collect(),
            "an integer",
        );
    }

    fn require_one_of(
        &mut self,
        rec: &mut Recorder,
        operand: ExprId,
        what: &str,
        bind: &BindResult,
        allowed: Vec<vn_sem::types::Type>,
        label: &str,
    ) {
        let ty = self.infer_type(rec, operand, bind);
        if ty.is_error() {
            return;
        }
        let accepted =
            vn_sem::types::Type::union(allowed, &mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if self.types_compatible_cached(&accepted, &ty, Some(bind)) {
            return;
        }
        self.emit(
            vn_core::Diagnostic::error(
                vn_core::ErrorCode::InvalidTypeOperator,
                format!(
                    "invalid operand: {what} needs {label}, got '{}'",
                    ty.display(&self.ty_table, &bind.interner)
                ),
            )
            .with_range(self.ast_arena.expr(operand).range),
        );
    }
}

fn numeric_types(
    keep: impl Fn(vn_core::NumKind) -> bool,
) -> impl Iterator<Item = vn_sem::types::Type> {
    vn_core::NumKind::ALL
        .into_iter()
        .filter(move |kind| keep(*kind))
        .map(vn_sem::types::Type::num)
}
