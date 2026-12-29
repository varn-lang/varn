use crate::package::{inlined_name, stmt_types, InlinePackage, ModuleTemplates};
use crate::walk::stmts_mut;
use crate::{
    BackendTy, EnumId, FnId, Resolution, SigId, Signature, Span, TirExpr, TirExprKind, TirFunction,
    TirImportKind, TirModule, TyTable,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeSet;
use std::sync::Arc;

pub trait TemplateSource {
    fn templates(&self, import_source: &str) -> Option<Arc<ModuleTemplates>>;
}

#[derive(Clone)]
struct Installed {
    id: FnId,
    slot: u32,
    sig: SigId,
}

struct Linker {
    base: u32,
    appended: Vec<TirFunction>,
    installed: FxHashMap<u64, Installed>,
}

impl Linker {
    fn install(
        &mut self,
        module: &mut TirModule,
        package: &InlinePackage,
        span: Span,
    ) -> Option<Installed> {
        let from = TyTable::from_portable(package.types.clone());
        let mut local: Vec<Installed> = Vec::with_capacity(package.functions.len());
        for (original, &key) in package.functions.iter().zip(&package.identities) {
            if let Some(done) = self.installed.get(&key) {
                local.push(done.clone());
                continue;
            }
            let mut function = original.clone();
            let mut ok = true;
            for ty in function.params.iter_mut().chain(function.locals.iter_mut()) {
                ok &= remap(&mut module.types, &from, ty);
            }
            ok &= remap(&mut module.types, &from, &mut function.return_ty);
            let mut body = std::mem::take(&mut function.body);
            stmt_types(&mut body, &mut |ty| {
                ok &= remap(&mut module.types, &from, ty)
            });
            stmts_mut(&mut body, &mut |expr| {
                expr.span = span;
                ok &= remap(&mut module.types, &from, &mut expr.ty);
                if let TirExprKind::Seq { stmts, .. } = &mut expr.kind {
                    stmt_types(stmts, &mut |ty| ok &= remap(&mut module.types, &from, ty));
                }
                if let TirExprKind::TypeArgs(args) = &mut expr.kind {
                    for ty in args {
                        ok &= remap(&mut module.types, &from, ty);
                    }
                }
            });
            stmts_mut(&mut body, &mut |expr| {
                if let (TirExprKind::Call { callee, .. }, Resolution::DirectFn(target)) =
                    (&mut expr.kind, expr.res.clone())
                {
                    match local.get(target.0 as usize) {
                        Some(dep) => {
                            expr.res = Resolution::DirectFn(dep.id);
                            **callee = TirExpr {
                                kind: TirExprKind::Var,
                                ty: BackendTy::Fn(dep.sig),
                                res: Resolution::GlobalSlot(dep.slot),
                                span,
                            };
                        }
                        None => ok = false,
                    }
                }
            });
            function.body = body;
            if !ok {
                return None;
            }
            let name = inlined_name(key, &original.name);
            let sig = module.types.intern_signature(Signature {
                params: function.params.clone(),
                return_ty: function.return_ty,
                has_rest: false,
            });
            function.sig = sig;
            function.name = name.clone();
            let slot = module.globals.len() as u32;
            module.globals.push(BackendTy::Fn(sig));
            module.global_names.push(name);
            let id = FnId(self.base + self.appended.len() as u32);
            self.appended.push(function);
            let installed = Installed { id, slot, sig };
            self.installed.insert(key, installed.clone());
            local.push(installed);
        }
        local.get(package.entry as usize).cloned()
    }
}

fn remap(to: &mut TyTable, from: &TyTable, ty: &mut BackendTy) -> bool {
    match to.import_ty(from, *ty) {
        Some(imported) => {
            *ty = imported;
            true
        }
        None => false,
    }
}

fn called_enum_methods(module: &mut TirModule) -> BTreeSet<(EnumId, Arc<str>)> {
    let mut called = BTreeSet::new();
    let mut note = |expr: &mut TirExpr| {
        if let TirExprKind::MethodCall { recv, name, .. } = &expr.kind
            && let Resolution::VtableSlot(_) = expr.res
            && let Some(id) = recv.ty.enum_id()
        {
            called.insert((id, name.clone()));
        }
    };
    for function in &mut module.functions {
        crate::walk::function_exprs_mut(function, &mut note);
    }
    crate::walk::function_exprs_mut(&mut module.top_level, &mut note);
    for def in &mut module.class_defs {
        crate::walk::class_def_exprs_mut(def, &mut note);
    }
    called
}

fn link_enum_methods(module: &mut TirModule, source: &dyn TemplateSource) {
    for (id, name) in called_enum_methods(module) {
        let Some(info) = module.enum_info(id) else {
            continue;
        };
        let Some(origin) = info.origin.clone() else {
            continue;
        };
        let Some(method) = source
            .templates(&origin)
            .and_then(|templates| templates.enum_method(&info.name, &name).cloned())
        else {
            continue;
        };
        let from = TyTable::from_portable(method.types.clone());
        let mut function = method.function.clone();
        let types = &mut module.types;
        let mut ok = true;
        let mut settle = |ty: &mut BackendTy| {
            if ty.enum_id().is_some() {
                *ty = BackendTy::enumeration(id);
            } else {
                ok &= remap(types, &from, ty);
            }
        };
        function
            .params
            .iter_mut()
            .chain(&mut function.locals)
            .for_each(&mut settle);
        settle(&mut function.return_ty);
        stmt_types(&mut function.body, &mut settle);
        stmts_mut(&mut function.body, &mut |expr| {
            settle(&mut expr.ty);
            if let Resolution::EnumVariant { enum_id, .. } = &mut expr.res {
                *enum_id = id;
            }
            if let TirExprKind::Seq { stmts, .. } = &mut expr.kind {
                stmt_types(stmts, &mut settle);
            }
        });
        if !ok {
            continue;
        }
        function.sig = module.types.intern_signature(Signature {
            params: function.params.clone(),
            return_ty: function.return_ty,
            has_rest: false,
        });
        let at = FnId(module.functions.len() as u32);
        module.functions.push(function);
        module.enum_fast_paths.insert((id, name), at);
    }
}

pub fn link(module: &mut TirModule, source: &dyn TemplateSource) {
    link_enum_methods(module, source);
    let mut linked: FxHashMap<u32, Arc<InlinePackage>> = FxHashMap::default();
    let mut constants: FxHashMap<u32, TirExpr> = FxHashMap::default();
    let mut inert_imports: Vec<usize> = Vec::new();
    for (index, import) in module.imports.iter().enumerate() {
        if import.is_type_only {
            continue;
        }
        let Some(templates) = source.templates(&import.source) else {
            continue;
        };
        let mut all = !import.specs.is_empty();
        for spec in &import.specs {
            let (package, constant) = match &spec.kind {
                TirImportKind::Named(name) => (templates.package(name), templates.constant(name)),
                TirImportKind::Namespace => (None, None),
            };
            let slot = module.global_names.iter().position(|n| *n == spec.local);
            match (package, constant, slot) {
                (Some(package), _, Some(slot)) => {
                    linked.insert(slot as u32, package.clone());
                }
                (None, Some(literal), Some(slot)) => {
                    constants.insert(slot as u32, literal.clone());
                }
                (Some(_), None, None)
                | (Some(_), Some(_), None)
                | (None, Some(_), None)
                | (None, None, None)
                | (None, None, Some(_)) => {
                    all = false;
                }
            }
        }
        if all && templates.inert {
            inert_imports.push(index);
        }
    }
    if linked.is_empty() && constants.is_empty() {
        return;
    }

    let mut functions = std::mem::take(&mut module.functions);
    let mut top_level = std::mem::replace(&mut module.top_level, empty_function());
    let mut class_defs = std::mem::take(&mut module.class_defs);
    let mut linker = Linker {
        base: functions.len() as u32,
        appended: Vec::new(),
        installed: FxHashMap::default(),
    };
    {
        let mut rewrite = |expr: &mut TirExpr| {
            let span = expr.span;
            if let (TirExprKind::Var, Resolution::GlobalSlot(slot)) = (&expr.kind, &expr.res)
                && let Some(literal) = constants.get(slot)
                && literal.ty.representation() == expr.ty.representation()
            {
                expr.kind = literal.kind.clone();
                expr.res = Resolution::None;
                return;
            }
            let TirExprKind::Call { callee, .. } = &mut expr.kind else {
                return;
            };
            let Resolution::GlobalSlot(slot) = callee.res else {
                return;
            };
            if !matches!(expr.res, Resolution::None) {
                return;
            }
            let Some(package) = linked.get(&slot) else {
                return;
            };
            if let Some(done) = linker.install(module, package, span) {
                expr.res = Resolution::DirectFn(done.id);
                **callee = TirExpr {
                    kind: TirExprKind::Var,
                    ty: BackendTy::Fn(done.sig),
                    res: Resolution::GlobalSlot(done.slot),
                    span,
                };
            }
        };
        for function in functions.iter_mut() {
            crate::walk::function_exprs_mut(function, &mut rewrite);
        }
        crate::walk::function_exprs_mut(&mut top_level, &mut rewrite);
        for def in class_defs.iter_mut() {
            crate::walk::class_def_exprs_mut(def, &mut rewrite);
        }
    }
    functions.append(&mut linker.appended);

    let mut referenced: FxHashSet<u32> = FxHashSet::default();
    {
        let mut note = |expr: &mut TirExpr| {
            if let Resolution::GlobalSlot(slot) = expr.res {
                referenced.insert(slot);
            }
        };
        for function in functions.iter_mut() {
            crate::walk::function_exprs_mut(function, &mut note);
        }
        crate::walk::function_exprs_mut(&mut top_level, &mut note);
        for def in class_defs.iter_mut() {
            crate::walk::class_def_exprs_mut(def, &mut note);
        }
    }
    module.functions = functions;
    module.top_level = top_level;
    module.class_defs = class_defs;

    let exported: FxHashSet<Arc<str>> = module.exports.iter().map(|e| e.local.clone()).collect();
    let removable: Vec<usize> = inert_imports
        .into_iter()
        .filter(|&index| {
            module.imports[index].specs.iter().all(|spec| {
                !exported.contains(&spec.local)
                    && module
                        .global_names
                        .iter()
                        .position(|n| *n == spec.local)
                        .is_some_and(|slot| !referenced.contains(&(slot as u32)))
            })
        })
        .collect();
    for index in removable.into_iter().rev() {
        module.imports.remove(index);
    }
}

fn empty_function() -> TirFunction {
    TirFunction {
        name: Arc::from(""),
        sig: SigId(0),
        params: Vec::new(),
        return_ty: BackendTy::Void,
        locals: Vec::new(),
        bindings: Vec::new(),
        body: Vec::new(),
        has_this: false,
        this_class: None,
        is_async: false,
        is_generator: false,
        has_rest: false,
        force_inline: false,
        type_args_param: None,
        type_captures: Vec::new(),
        type_scopes: Vec::new(),
    }
}
