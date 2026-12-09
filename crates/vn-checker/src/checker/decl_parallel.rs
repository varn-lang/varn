use super::Checker;
use vn_core::diagnostics::{Diagnostic, ErrorCode};
use vn_core::LangPrimitive;
use vn_sem::bind::BindResult;
use vn_sem::types::{awaited, is_sendable_at, CheckerTyTable, Type};

fn function_of(decl: &vn_core::ast::Decl) -> Option<&vn_core::ast::FunctionDecl> {
    if let vn_core::ast::Decl::Function(f) = decl {
        return Some(f);
    }
    if let vn_core::ast::Decl::Export(vn_core::ast::ExportDecl::Decl { declaration, .. }) = decl {
        return function_of(declaration);
    }
    None
}

impl<'r> Checker<'r> {
    pub(super) fn check_parallel_shape(
        &mut self,
        f: &vn_core::ast::FunctionDecl,
        name: &str,
        exported_at_module_level: bool,
        bind: &BindResult,
    ) {
        let reject = |checker: &mut Self, reason: String| {
            checker.emit(
                Diagnostic::error(
                    ErrorCode::InvalidDecoratorTarget,
                    format!("`@parallel` function '{name}' {reason}"),
                )
                .with_range(f.range),
            );
        };
        if !exported_at_module_level {
            reject(
                self,
                "must be declared with `export` at the top level of a module: each call starts a worker that loads the module and calls the export".to_string(),
            );
            return;
        }
        if !f.modifiers.is_async {
            reject(
                self,
                "must be `async`: the call returns a Task that settles when the worker finishes"
                    .to_string(),
            );
            return;
        }
        if f.modifiers.is_generator
            || !f.type_params.is_empty()
            || f.params.iter().any(|p| p.is_rest)
        {
            reject(
                self,
                "cannot be a generator, generic or take rest parameters: the worker receives a fixed list of values".to_string(),
            );
            return;
        }
        for param in &f.params {
            let Some(annotation) = &param.type_ann else {
                reject(
                    self,
                    "must annotate every parameter: the static type decides what can be sent"
                        .to_string(),
                );
                return;
            };
            let ty = self.resolve_type_node_cached(annotation, bind);
            if !self.type_sendable(&ty, &self.ty_table, bind, 0) {
                let shown = ty.display(&self.ty_table, &bind.interner);
                reject(
                    self,
                    format!("takes a parameter of type '{shown}', which cannot be sent to a worker: use numbers, `str`, `char`, `bool`, `bigint`, `decimal`, `null`, distinct types over them, or arrays and unions of those"),
                );
                return;
            }
        }
        let Some(annotation) = &f.return_type else {
            reject(
                self,
                "must declare its result type: the static type decides what can be sent back"
                    .to_string(),
            );
            return;
        };
        let declared = self.resolve_type_node_cached(annotation, bind);
        let result = awaited(&declared, &self.ty_table);
        let is_void = matches!(
            self.ty_table.get(result.0),
            vn_core::TypeKind::Primitive(LangPrimitive::Void)
        );
        if !is_void && !self.type_sendable(&result, &self.ty_table, bind, 0) {
            let shown = Type::display(&result, &self.ty_table, &bind.interner);
            reject(
                self,
                format!("returns '{shown}', which cannot be sent back from a worker: use numbers, `str`, `char`, `bool`, `bigint`, `decimal`, `null`, distinct types over them, or arrays and unions of those"),
            );
        }
    }

    fn type_sendable(
        &self,
        ty: &Type,
        table: &CheckerTyTable,
        bind: &BindResult,
        depth: u32,
    ) -> bool {
        is_sendable_at(ty, table, depth, &mut |name, origin, depth| {
            self.named_sendable(bind, name, origin, depth)
        })
    }

    fn named_sendable(
        &self,
        bind: &BindResult,
        name: vn_core::Atom,
        origin: Option<vn_core::Atom>,
        depth: u32,
    ) -> bool {
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|origin| self.resolve_bind_atom(bind, origin));
        let foreign = self.foreign_owner(bind, &name, origin.as_deref());
        let owner: &BindResult = foreign.as_deref().unwrap_or(bind);
        if let Some(variants) = owner.sum_variant_fields.get(name.as_ref()) {
            return variants.values().all(|fields| {
                fields
                    .iter()
                    .all(|(_, ty)| self.type_sendable(ty, &owner.ty_table, owner, depth))
            });
        }
        if let Some(info) = owner.type_members.classes.get(name.as_ref())
            && info.is_struct
        {
            return info.members.iter().all(|member| {
                member.is_static
                    || match member.kind {
                        vn_sem::types::ClassMemberKind::Property => {
                            self.type_sendable(&member.ty, &owner.ty_table, owner, depth)
                        }
                        vn_sem::types::ClassMemberKind::Constructor
                        | vn_sem::types::ClassMemberKind::Method
                        | vn_sem::types::ClassMemberKind::Function
                        | vn_sem::types::ClassMemberKind::Variable
                        | vn_sem::types::ClassMemberKind::Getter
                        | vn_sem::types::ClassMemberKind::Setter
                        | vn_sem::types::ClassMemberKind::Type(_) => true,
                    }
            });
        }
        false
    }

    pub(super) fn check_parallel_module(
        &mut self,
        program: &vn_core::ast::Program,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let parallel = vn_core::ast::decorator_kind::BuiltinDecoratorKind::Parallel;
        let hosts_parallel = program.body.iter().any(|&stmt| {
            let vn_core::ast::StmtKind::Decl(decl) = &arena.stmt(stmt).kind else {
                return false;
            };
            let function = function_of(decl);
            function.is_some_and(|f| self.has_builtin(&f.decorators, bind, parallel))
        });
        if !hosts_parallel {
            return;
        }
        for &stmt in &program.body {
            let node = arena.stmt(stmt);
            if matches!(node.kind, vn_core::ast::StmtKind::Decl(_)) {
                continue;
            }
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidDecoratorTarget,
                    "a module with `@parallel` functions can only hold declarations: every worker loads it again, and a loose statement would run once per worker",
                )
                .with_range(node.range),
            );
        }
    }
}
