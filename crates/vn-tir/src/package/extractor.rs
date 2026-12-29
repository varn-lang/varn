use super::*;

pub fn extract(module: &TirModule) -> ModuleTemplates {
    let constants = module_constants(module);
    let mut exports = Vec::new();
    let mut exported_constants = Vec::new();
    for export in &module.exports {
        if export.reexport_from.is_none()
            && !export.namespace
            && let Some(slot) = module.global_names.iter().position(|n| *n == export.local)
            && let Some(literal) = constants.get(&(slot as u32))
        {
            exported_constants.push((export.exported.clone(), literal.clone()));
        }
        if export.reexport_from.is_some() || export.namespace {
            continue;
        }
        let Some(id) = free_function(module, &export.local) else {
            continue;
        };
        let mut extractor = Extractor {
            module,
            types: TyTable::default(),
            functions: Vec::new(),
            identities: Vec::new(),
            nodes: 0,
            done: FxHashMap::default(),
            active: Vec::new(),
            constants: &constants,
        };
        if let Some(entry) = extractor.include(id) {
            exports.push((
                export.exported.clone(),
                Arc::new(InlinePackage {
                    functions: extractor.functions,
                    identities: extractor.identities,
                    entry,
                    types: extractor.types.to_portable(),
                }),
            ));
        }
    }
    ModuleTemplates {
        enums: fast_path::extract(module),
        exports,
        constants: exported_constants,
        inert: is_inert(module),
    }
}

pub(super) struct Extractor<'m> {
    module: &'m TirModule,
    types: TyTable,
    functions: Vec<TirFunction>,
    identities: Vec<u64>,
    nodes: usize,
    done: FxHashMap<FnId, u32>,
    active: Vec<FnId>,
    constants: &'m FxHashMap<u32, TirExpr>,
}

impl Extractor<'_> {
    pub(super) fn include(&mut self, id: FnId) -> Option<u32> {
        if let Some(&index) = self.done.get(&id) {
            return Some(index);
        }
        if self.active.contains(&id) {
            return None;
        }
        let source = self.module.function(id)?;
        if source.has_this
            || source.this_class.is_some()
            || source.force_inline
            || !body_inlinable(source, CallSite::natural(source), false)
        {
            return None;
        }
        self.nodes += node_count(source);
        if self.nodes > PACKAGE_NODE_BUDGET {
            return None;
        }
        let mut function = source.clone();
        self.active.push(id);
        let portable = self.portable(&mut function);
        self.active.pop();
        if !portable {
            return None;
        }
        let identity = self.identity(&function)?;
        let index = self.functions.len() as u32;
        self.identities.push(identity);
        self.functions.push(function);
        self.done.insert(id, index);
        Some(index)
    }

    pub(super) fn identity(&self, portable: &TirFunction) -> Option<u64> {
        let mut function = portable.clone();
        function.name = Arc::from(declared_name(&portable.name));
        let mut types = TyTable::default();
        let mut callees = Vec::new();
        let mut ok = true;
        let mut canonical = |ty: &mut BackendTy| match types.import_ty(&self.types, *ty) {
            Some(imported) => *ty = imported,
            None => ok = false,
        };
        for ty in function.params.iter_mut().chain(function.locals.iter_mut()) {
            canonical(ty);
        }
        canonical(&mut function.return_ty);
        stmt_types(&mut function.body, &mut canonical);
        stmts_mut(&mut function.body, &mut |expr| {
            canonical(&mut expr.ty);
            if let TirExprKind::Seq { stmts, .. } = &mut expr.kind {
                stmt_types(stmts, &mut canonical);
            }
            if let TirExprKind::TypeArgs(args) = &mut expr.kind {
                args.iter_mut().for_each(&mut canonical);
            }
            if let Resolution::DirectFn(target) = expr.res {
                callees.push(self.identities.get(target.0 as usize).copied());
                expr.res = Resolution::DirectFn(FnId(0));
            }
        });
        if !ok {
            return None;
        }
        let callees: Vec<u64> = callees.into_iter().collect::<Option<_>>()?;
        let bytes = postcard::to_allocvec(&(function, types.to_portable(), callees)).ok()?;
        Some(vn_core::fingerprint::fingerprint(&bytes))
    }

    pub(super) fn ty(&mut self, ty: &mut BackendTy) -> bool {
        match self.types.import_ty(&self.module.types, *ty) {
            Some(imported) => {
                *ty = imported;
                true
            }
            None => false,
        }
    }

    pub(super) fn portable(&mut self, function: &mut TirFunction) -> bool {
        let mut ok = true;
        function.sig = crate::SigId(0);
        for ty in function.params.iter_mut().chain(function.locals.iter_mut()) {
            ok &= self.ty(ty);
        }
        ok &= self.ty(&mut function.return_ty);
        let mut body = std::mem::take(&mut function.body);
        stmt_types(&mut body, &mut |ty| ok &= self.ty(ty));
        stmts_mut(&mut body, &mut |expr| ok &= self.expr(expr));
        function.body = body;
        ok
    }

    pub(super) fn expr(&mut self, expr: &mut TirExpr) -> bool {
        expr.span = Span::EMPTY;
        if !self.ty(&mut expr.ty) {
            return false;
        }
        if let (TirExprKind::Var, Resolution::GlobalSlot(slot)) = (&expr.kind, &expr.res)
            && let Some(literal) = self.constants.get(slot)
        {
            if literal.ty.representation() != expr.ty.representation() {
                return false;
            }
            expr.kind = literal.kind.clone();
            expr.res = Resolution::None;
        }
        if let TirExprKind::ShapeTest { target, .. } = &mut expr.kind
            && !self.ty(target)
        {
            return false;
        }
        match &mut expr.kind {
            TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
            | TirExprKind::NullLit
            | TirExprKind::DecimalLit(_)
            | TirExprKind::BigIntLit(_)
            | TirExprKind::Var
            | TirExprKind::Binary { .. }
            | TirExprKind::Unary { .. }
            | TirExprKind::Index { .. }
            | TirExprKind::Assign { .. }
            | TirExprKind::ArrayLit(_)
            | TirExprKind::TupleLit(_)
            | TirExprKind::Cast { .. }
            | TirExprKind::Checked { .. }
            | TirExprKind::Select { .. }
            | TirExprKind::Length { .. }
            | TirExprKind::RangeLit { .. }
            | TirExprKind::Field { .. }
            | TirExprKind::Await { .. }
            | TirExprKind::MethodCall { .. } => {}
            TirExprKind::Call { callee, args } => match expr.res {
                Resolution::DirectFn(target) => {
                    let Some(index) = self.include(target) else {
                        return false;
                    };
                    expr.res = Resolution::DirectFn(FnId(index));
                    **callee = placeholder(Resolution::None);
                }
                Resolution::NativeOp(_) | Resolution::NativeDecode { .. } => {
                    if args.is_empty() {
                        return false;
                    }
                    **callee = placeholder(Resolution::None);
                }
                Resolution::Intrinsic(_) => **callee = placeholder(Resolution::None),
                Resolution::None
                | Resolution::Local(_)
                | Resolution::Param(_)
                | Resolution::Upvalue(_)
                | Resolution::GlobalSlot(_)
                | Resolution::NativeGlobal(_)
                | Resolution::ModuleSlot { .. }
                | Resolution::FieldSlot(_)
                | Resolution::StaticField(_)
                | Resolution::InterfaceMember(_)
                | Resolution::RecordSlot(_)
                | Resolution::VtableSlot(_)
                | Resolution::EnumVariant { .. }
                | Resolution::ByName { .. } => {}
            },
            TirExprKind::Seq { stmts, .. } => {
                let mut ok = true;
                stmt_types(stmts, &mut |ty| ok &= self.ty(ty));
                if !ok {
                    return false;
                }
            }
            TirExprKind::TypeArgs(args) => {
                let mut ok = true;
                for ty in args {
                    ok &= self.ty(ty);
                }
                if !ok {
                    return false;
                }
            }
            TirExprKind::ObjectLit { .. }
            | TirExprKind::Yield { .. }
            | TirExprKind::Discriminant { .. }
            | TirExprKind::VariantName { .. }
            | TirExprKind::VariantPayload { .. }
            | TirExprKind::TypeTest { .. }
            | TirExprKind::KindTest { .. }
            | TirExprKind::DynamicTypeTest { .. }
            | TirExprKind::ShapeTest { .. }
            | TirExprKind::Closure { .. }
            | TirExprKind::New { .. }
            | TirExprKind::MakeVariant { .. }
            | TirExprKind::SuperCall { .. }
            | TirExprKind::SuperMethodCall { .. }
            | TirExprKind::SuperField { .. }
            | TirExprKind::ExtensionCall { .. }
            | TirExprKind::BindExtension { .. } => return false,
        }
        match &expr.res {
            Resolution::None
            | Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. } => true,
            Resolution::DirectFn(_) => matches!(expr.kind, TirExprKind::Call { .. }),
            Resolution::Upvalue(_)
            | Resolution::GlobalSlot(_)
            | Resolution::NativeGlobal(_)
            | Resolution::ModuleSlot { .. }
            | Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::EnumVariant { .. }
            | Resolution::ByName { .. } => false,
        }
    }
}
