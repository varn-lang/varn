use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_sem::bind::BindResult;

use super::super::members::resolve_extension;

impl<'r> Checker<'r> {
    pub(super) fn record_extension_call(
        &mut self,
        rec: &mut Recorder,
        callee: ExprId,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = &arena.expr(callee).kind
        else {
            return;
        };
        let (object, property) = (*object, *property);
        let ExprKind::Identifier { name: method_name } = &arena.expr(property).kind else {
            return;
        };
        let obj_ty_raw = self.infer_type(rec, object, bind);
        let obj_ty = obj_ty_raw.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if let Some(mangled) = resolve_extension(
            self,
            vn_core::extension_names::ExtensionKind::Method,
            &obj_ty,
            bind.interner.resolve(*method_name),
            bind,
        ) && !bind.extensions.forwarded.contains(&mangled)
        {
            let takes_type_args = bind
                .interner
                .get(mangled.as_ref())
                .and_then(|atom| {
                    bind.scopes
                        .get(bind.global_scope)
                        .resolve(atom, &bind.scopes)
                })
                .is_some_and(|sid| bind.arena.get(sid).takes_type_args);
            if takes_type_args {
                rec.desugar.typed_extensions.insert(range.start.offset);
                let received =
                    crate::checker_expressions::members::member_util::extension_receiver_args(
                        self, bind, &mangled, &obj_ty,
                    );
                rec.desugar
                    .extension_type_args
                    .insert(range.start.offset, received);
            }
            rec.desugar
                .extension_calls
                .insert(range.start.offset, mangled);
        }
    }
}
