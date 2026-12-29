use super::{stmt_types, EnumMethod, ExportedEnums};
use crate::inlinable::{body_inlinable, CallSite};
use crate::walk::{stmts_mut, visit_stmts};
use crate::{
    BackendTy, EnumId, Resolution, Span, TirArg, TirClassDef, TirExpr, TirExprKind, TirFunction,
    TirModule, TirStmt, TirUnOp, TyListId, TyTable,
};
use std::sync::Arc;

const RECEIVER: BackendTy = BackendTy::enumeration(EnumId(0));

pub(super) fn extract(module: &TirModule) -> ExportedEnums {
    let mut out = Vec::new();
    for def in &module.class_defs {
        let exported = (module.exports.iter())
            .any(|export| export.local == def.name && export.reexport_from.is_none());
        let Some(id) = def.enum_id.filter(|_| exported) else {
            continue;
        };
        let methods = methods_of(module, def, id);
        if !methods.is_empty() {
            out.push((def.name.clone(), methods));
        }
    }
    out
}

fn methods_of(module: &TirModule, def: &TirClassDef, id: EnumId) -> Vec<Arc<EnumMethod>> {
    let Some(info) = module.enum_info(id) else {
        return Vec::new();
    };
    (0u16..)
        .zip(&info.members)
        .filter_map(|(slot, member)| {
            let found = def.instance_member(&member.name)?;
            let source = module.function(found.func)?;
            let settled = found.decorators.is_empty()
                && source.has_this
                && source.type_args_param.is_none()
                && body_inlinable(source, CallSite::Called, false);
            if !settled {
                return None;
            }
            let mut types = TyTable::default();
            let function = FastPath {
                module,
                receiver: id,
                name: &member.name,
                slot,
                types: &mut types,
            }
            .of(source)?;
            Some(Arc::new(EnumMethod {
                name: member.name.clone(),
                function,
                types: types.to_portable(),
            }))
        })
        .collect()
}

struct FastPath<'m> {
    module: &'m TirModule,
    receiver: EnumId,
    name: &'m Arc<str>,
    slot: u16,
    types: &'m mut TyTable,
}

impl FastPath<'_> {
    fn of(mut self, source: &TirFunction) -> Option<TirFunction> {
        let mut function = source.clone();
        let mut settles = false;
        self.leave_by_calling(&mut function.body, source, &mut settles);
        if !settles || !stmts_are_quiet(&function.body) {
            return None;
        }
        let mut quiet = true;
        visit_stmts(&function.body, &mut |e| quiet &= is_quiet(self.name, e));
        if !quiet {
            return None;
        }

        let mut ok = true;
        for ty in function.params.iter_mut().chain(&mut function.locals) {
            ok &= self.port(ty);
        }
        ok &= self.port(&mut function.return_ty);
        stmt_types(&mut function.body, &mut |ty| ok &= self.port(ty));
        stmts_mut(&mut function.body, &mut |e| {
            e.span = Span::EMPTY;
            ok &= self.port(&mut e.ty);
            if let Resolution::EnumVariant { enum_id, .. } = &mut e.res {
                ok &= *enum_id == self.receiver;
                *enum_id = EnumId(0);
            }
            if let TirExprKind::Seq { stmts, .. } = &mut e.kind {
                stmt_types(stmts, &mut |ty| ok &= self.port(ty));
            }
        });
        function.sig = crate::SigId(0);
        function.bindings.clear();
        function.type_scopes.clear();
        ok.then_some(function)
    }

    fn port(&mut self, ty: &mut BackendTy) -> bool {
        if ty.enum_id() == Some(self.receiver) {
            *ty = RECEIVER;
            return true;
        }
        match self.types.import_ty(&self.module.types, *ty) {
            Some(imported) => {
                *ty = imported;
                true
            }
            None => false,
        }
    }

    fn leave_by_calling(&self, body: &mut [TirStmt], source: &TirFunction, settles: &mut bool) {
        for stmt in body {
            match stmt {
                TirStmt::Throw(_) | TirStmt::NoMatch(_) => {
                    *stmt = TirStmt::Return(Some(self.call(source)));
                }
                TirStmt::Return(_) => *settles = true,
                TirStmt::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    self.leave_by_calling(then_body, source, settles);
                    self.leave_by_calling(else_body, source, settles);
                }
                TirStmt::Expr(_)
                | TirStmt::Let { .. }
                | TirStmt::Loop { .. }
                | TirStmt::Break
                | TirStmt::Continue
                | TirStmt::Try { .. }
                | TirStmt::BuildClass(_) => {}
            }
        }
    }

    fn call(&self, source: &TirFunction) -> TirExpr {
        let read = |ty, res| TirExpr {
            kind: TirExprKind::Var,
            ty,
            res,
            span: Span::EMPTY,
        };
        let args = (0u32..)
            .zip(&source.params)
            .map(|(at, ty)| TirArg::Expr(read(*ty, Resolution::Param(at))))
            .collect();
        TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(read(
                    BackendTy::Enum(self.receiver, TyListId::NONE),
                    Resolution::None,
                )),
                name: self.name.clone(),
                args,
            },
            ty: source.return_ty,
            res: Resolution::VtableSlot(self.slot),
            span: Span::EMPTY,
        }
    }
}

fn stmts_are_quiet(body: &[TirStmt]) -> bool {
    body.iter().all(|stmt| match stmt {
        TirStmt::Expr(_) | TirStmt::Let { .. } | TirStmt::Return(_) => true,
        TirStmt::If {
            then_body,
            else_body,
            ..
        } => stmts_are_quiet(then_body) && stmts_are_quiet(else_body),
        TirStmt::Loop { .. }
        | TirStmt::Break
        | TirStmt::Continue
        | TirStmt::Throw(_)
        | TirStmt::NoMatch(_)
        | TirStmt::Try { .. }
        | TirStmt::BuildClass(_) => false,
    })
}

fn compares_scalars(e: &TirExpr) -> bool {
    match e.ty.representation() {
        BackendTy::Num(_) | BackendTy::Bool | BackendTy::Char => true,
        BackendTy::Literal(_)
        | BackendTy::Unique(..)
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
        | BackendTy::Enum(..)
        | BackendTy::Record(_)
        | BackendTy::Fn(_)
        | BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Dynamic(_) => false,
    }
}

fn is_quiet(method: &Arc<str>, e: &TirExpr) -> bool {
    match &e.kind {
        TirExprKind::IntLit(_)
        | TirExprKind::FloatLit(_)
        | TirExprKind::BoolLit(_)
        | TirExprKind::StrLit(_)
        | TirExprKind::CharLit(_)
        | TirExprKind::NullLit
        | TirExprKind::Discriminant { .. }
        | TirExprKind::VariantPayload { .. }
        | TirExprKind::Select { .. }
        | TirExprKind::Cast { .. } => true,
        TirExprKind::Seq { stmts, .. } => stmts_are_quiet(stmts),
        TirExprKind::Var => matches!(
            e.res,
            Resolution::None | Resolution::Local(_) | Resolution::Param(_)
        ),
        TirExprKind::Binary { op, lhs, rhs } => {
            use vn_core::BinOp;
            matches!(
                op,
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
            ) && compares_scalars(lhs)
                && compares_scalars(rhs)
        }
        TirExprKind::Unary { op, .. } => match op {
            TirUnOp::Scalar(vn_core::UnOp::Not) | TirUnOp::IsNull => true,
            TirUnOp::Scalar(_) | TirUnOp::IsAbsent | TirUnOp::Present | TirUnOp::ToStr => false,
        },
        TirExprKind::MethodCall { name, .. } => name == method && e.span == Span::EMPTY,
        TirExprKind::DecimalLit(_)
        | TirExprKind::BigIntLit(_)
        | TirExprKind::TypeArgs(_)
        | TirExprKind::Field { .. }
        | TirExprKind::Index { .. }
        | TirExprKind::Call { .. }
        | TirExprKind::Assign { .. }
        | TirExprKind::ArrayLit(_)
        | TirExprKind::TupleLit(_)
        | TirExprKind::ObjectLit { .. }
        | TirExprKind::Await { .. }
        | TirExprKind::Yield { .. }
        | TirExprKind::VariantName { .. }
        | TirExprKind::TypeTest { .. }
        | TirExprKind::KindTest { .. }
        | TirExprKind::DynamicTypeTest { .. }
        | TirExprKind::ShapeTest { .. }
        | TirExprKind::Checked { .. }
        | TirExprKind::Closure { .. }
        | TirExprKind::New { .. }
        | TirExprKind::MakeVariant { .. }
        | TirExprKind::SuperCall { .. }
        | TirExprKind::SuperMethodCall { .. }
        | TirExprKind::SuperField { .. }
        | TirExprKind::RangeLit { .. }
        | TirExprKind::ExtensionCall { .. }
        | TirExprKind::BindExtension { .. }
        | TirExprKind::Length { .. } => false,
    }
}
