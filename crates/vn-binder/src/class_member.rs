use super::Binder;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{ClassMember, Decorator, Param};
use vn_sem::infer::pattern_lead_name;
use vn_sem::symbol::{Symbol, SymbolKind};
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};
use vn_sem::types::{FunctionParam, FunctionType, Type};

impl<'r> Binder<'r> {
    pub(crate) fn collect_class_member(
        &mut self,
        member: &ClassMember,
        class_is_declare: bool,
        _methods: &mut FxHashMap<Arc<str>, Type>,
        members: &mut Vec<ClassMemberInfo>,
    ) {
        let first = members.len();
        self.collect_member_entries(member, class_is_declare, members);
        if let Some(doc) = self.doc_at(member_start(member))
            && let Some(entry) = members.get_mut(first)
        {
            entry.doc = Some(doc.clone());
            if let Some(id) = entry.symbol_id {
                let atom = self.intern_local(&doc);
                self.arena.get_mut(id).doc = Some(atom);
            }
        }
    }

    pub(crate) fn push_constructor_entry(
        &mut self,
        params: &[Param],
        range: &vn_core::SourceRange,
        decorators: &[Decorator],
        visibility: Option<vn_core::ast::Visibility>,
        members: &mut Vec<ClassMemberInfo>,
    ) {
        let ps: Vec<FunctionParam> = params
            .iter()
            .map(|p| self.function_param(p, super::binding_types::ParamSite::Declared))
            .collect();

        let fn_ty = Type::fn_(
            FunctionType {
                params: ps,
                return_type: Type::Void.0,
                is_arrow: false,
                type_params: vec![],
                type_param_defaults: Vec::new(),
                type_param_constraints: Vec::new(),
            },
            &mut *std::sync::Arc::make_mut(&mut self.ty_table),
        );

        let ctor_atom = self.intern_local(vn_core::TokenKind::Constructor.as_str());
        let mut sym = Symbol::new(SymbolKind::Method, ctor_atom, range.start.line).with_type(fn_ty);
        sym.col = range.start.column;
        sym.offset = range.start.offset;
        sym.has_explicit_type = true;
        let symbol_id = self.arena.push(sym);
        crate::decorator_attrs::record_decorators(self, symbol_id, decorators);

        members.push(ClassMemberInfo {
            name: Arc::from(vn_core::TokenKind::Constructor.as_str()),
            kind: ClassMemberKind::Constructor,
            is_async: false,
            is_generator: false,
            is_static: false,
            is_optional: false,
            line: range.start.line.saturating_sub(1),
            col: range.start.column,
            offset: range.start.offset,
            ty: fn_ty,
            members: Vec::new(),
            visibility,
            is_abstract: false,
            is_readonly: false,
            is_override: false,
            symbol_id: Some(symbol_id),
            ..Default::default()
        });
    }

    fn collect_member_entries(
        &mut self,
        member: &ClassMember,
        class_is_declare: bool,
        members: &mut Vec<ClassMemberInfo>,
    ) {
        match member {
            ClassMember::Constructor {
                visibility,
                params,
                range,
                decorators,
                ..
            } => {
                self.push_constructor_entry(params, range, decorators, *visibility, members);

                for p in params {
                    if p.modifiers.visibility.is_some() || p.modifiers.is_readonly {
                        let name_str = pattern_lead_name(&p.pattern, &self.interner).to_owned();
                        let key_rc: Arc<str> = Arc::from(name_str.as_str());
                        let key_atom = self.intern_local(&name_str);
                        let ty = self.param_type(p, super::binding_types::ParamSite::Declared);

                        let mut sym =
                            Symbol::new(SymbolKind::Property, key_atom, p.range.start.line)
                                .with_type(ty);
                        sym.col = p.range.start.column;
                        sym.offset = p.range.start.offset;
                        sym.has_explicit_type = p.type_ann.is_some();
                        let symbol_id = self.arena.push(sym);

                        members.push(ClassMemberInfo {
                            name: key_rc,
                            kind: ClassMemberKind::Property,
                            is_async: false,
                            is_generator: false,
                            is_static: false,
                            is_optional: false,
                            line: p.range.start.line.saturating_sub(1),
                            col: p.range.start.column,
                            offset: p.range.start.offset,
                            ty,
                            members: Vec::new(),
                            visibility: p.modifiers.visibility,
                            is_abstract: false,
                            is_readonly: p.modifiers.is_readonly,
                            is_override: false,
                            has_init: p.default.is_some(),
                            symbol_id: Some(symbol_id),
                            ..Default::default()
                        });
                    }
                }
            }
            ClassMember::Property {
                key,
                type_ann,
                init,
                modifiers,
                range,
                key_range,
                decorators,
                ..
            } => {
                let key_rc: Arc<str> = Arc::from(self.interner.resolve(*key));
                let ty = match (type_ann, init) {
                    (Some(ann), _) => self.resolve_type(ann),
                    (None, Some(init)) => self.infer_expr_type_self(*init),
                    (None, None) => {
                        self.emit(
                            vn_core::Diagnostic::error(
                                vn_core::ErrorCode::TypeAnnotationRequired,
                                format!(
                                    "property '{key_rc}' needs a type annotation or an initializer"
                                ),
                            )
                            .with_range(*range),
                        );
                        Type::Error
                    }
                };

                let mut sym =
                    Symbol::new(SymbolKind::Property, *key, key_range.start.line).with_type(ty);
                sym.col = key_range.start.column;
                sym.offset = key_range.start.offset;
                sym.has_explicit_type = type_ann.is_some();
                let symbol_id = self.arena.push(sym);
                crate::decorator_attrs::record_decorators(self, symbol_id, decorators);

                members.push(ClassMemberInfo {
                    name: key_rc,
                    kind: ClassMemberKind::Property,
                    is_async: false,
                    is_generator: false,
                    is_static: modifiers.is_static,
                    is_optional: false,
                    line: key_range.start.line.saturating_sub(1),
                    col: key_range.start.column,
                    offset: key_range.start.offset,
                    ty,
                    members: Vec::new(),
                    visibility: modifiers.visibility,
                    is_abstract: false,
                    is_readonly: modifiers.is_readonly,
                    is_override: modifiers.is_override,
                    has_init: init.is_some(),
                    symbol_id: Some(symbol_id),
                    ..Default::default()
                });
            }
            ClassMember::Method {
                key,
                type_params,
                params,
                return_type,
                modifiers,
                key_range,
                decorators,
                ..
            } => {
                let key_rc: Arc<str> = Arc::from(self.interner.resolve(*key));
                let takes_type_args = vn_core::ast::decorators::takes_type_args(
                    vn_core::ast::decorators::GenericShape {
                        type_params,
                        params,
                        decorators,
                        is_declare: class_is_declare || modifiers.is_declare,
                    },
                    self.ast_arena,
                    &self.interner,
                );
                let declared_ret = return_type.as_ref().map(|ann| self.resolve_type(ann));
                if (class_is_declare || modifiers.is_declare || modifiers.is_abstract)
                    && let Some(declared) = declared_ret
                {
                    self.require_task_signature(
                        declared,
                        return_type.as_ref(),
                        modifiers.is_async,
                        modifiers.is_generator,
                    );
                }
                let ret = vn_sem::types::callable_return(
                    declared_ret,
                    modifiers.is_async,
                    modifiers.is_generator,
                    &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                );

                let ps: Vec<FunctionParam> = params
                    .iter()
                    .map(|p| self.function_param(p, super::binding_types::ParamSite::Declared))
                    .collect();

                let generics = self.type_param_signature(type_params);

                let fn_ty = Type::fn_(
                    FunctionType {
                        params: ps,
                        return_type: ret.0,
                        is_arrow: false,
                        type_params: generics.names,
                        type_param_defaults: generics.defaults,
                        type_param_constraints: generics.constraints,
                    },
                    &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                );

                let mut sym =
                    Symbol::new(SymbolKind::Method, *key, key_range.start.line).with_type(fn_ty);
                sym.col = key_range.start.column;
                sym.offset = key_range.start.offset;
                sym.has_explicit_type = return_type.is_some();
                sym.is_async = modifiers.is_async;
                sym.is_generator = modifiers.is_generator;
                let symbol_id = self.arena.push(sym);
                crate::decorator_attrs::record_decorators(self, symbol_id, decorators);

                members.push(ClassMemberInfo {
                    takes_type_args,
                    name: key_rc,
                    kind: ClassMemberKind::Method,
                    is_async: modifiers.is_async,
                    is_generator: modifiers.is_generator,
                    is_static: modifiers.is_static,
                    is_optional: false,
                    line: key_range.start.line.saturating_sub(1),
                    col: key_range.start.column,
                    offset: key_range.start.offset,
                    ty: fn_ty,
                    members: Vec::new(),
                    visibility: modifiers.visibility,
                    is_abstract: modifiers.is_abstract,
                    is_readonly: false,
                    is_override: modifiers.is_override,
                    symbol_id: Some(symbol_id),
                    ..Default::default()
                });
            }
            ClassMember::Getter {
                key,
                return_type,
                modifiers,
                key_range,
                decorators,
                ..
            } => {
                let key_rc: Arc<str> = Arc::from(self.interner.resolve(*key));
                let ty = return_type
                    .as_ref()
                    .map(|ann| self.resolve_type(ann))
                    .unwrap_or(Type::Error);

                let mut sym =
                    Symbol::new(SymbolKind::Property, *key, key_range.start.line).with_type(ty);
                sym.col = key_range.start.column;
                sym.offset = key_range.start.offset;
                sym.has_explicit_type = return_type.is_some();
                let symbol_id = self.arena.push(sym);
                crate::decorator_attrs::record_decorators(self, symbol_id, decorators);

                members.push(ClassMemberInfo {
                    name: key_rc,
                    kind: ClassMemberKind::Getter,
                    is_async: false,
                    is_generator: false,
                    is_static: modifiers.is_static,
                    is_optional: false,
                    line: key_range.start.line.saturating_sub(1),
                    col: key_range.start.column,
                    offset: key_range.start.offset,
                    ty,
                    members: Vec::new(),
                    visibility: modifiers.visibility,
                    is_abstract: modifiers.is_abstract,
                    is_readonly: false,
                    is_override: false,
                    symbol_id: Some(symbol_id),
                    ..Default::default()
                });
            }
            ClassMember::Setter {
                key,
                param,
                modifiers,
                key_range,
                decorators,
                ..
            } => {
                let key_rc: Arc<str> = Arc::from(self.interner.resolve(*key));
                let ty = self.param_type(param, super::binding_types::ParamSite::Declared);

                let has_explicit = param.type_ann.is_some();

                let mut sym =
                    Symbol::new(SymbolKind::Property, *key, key_range.start.line).with_type(ty);
                sym.col = key_range.start.column;
                sym.offset = key_range.start.offset;
                sym.has_explicit_type = has_explicit;
                let symbol_id = self.arena.push(sym);
                crate::decorator_attrs::record_decorators(self, symbol_id, decorators);

                members.push(ClassMemberInfo {
                    name: key_rc,
                    kind: ClassMemberKind::Setter,
                    is_async: false,
                    is_generator: false,
                    is_static: modifiers.is_static,
                    is_optional: false,
                    line: key_range.start.line.saturating_sub(1),
                    col: key_range.start.column,
                    offset: key_range.start.offset,
                    ty,
                    members: Vec::new(),
                    visibility: modifiers.visibility,
                    is_abstract: modifiers.is_abstract,
                    is_readonly: false,
                    is_override: false,
                    symbol_id: Some(symbol_id),
                    ..Default::default()
                });
            }
            ClassMember::Field {
                key,
                key_range,
                type_ann,
                default,
                visibility,
                ..
            } => {
                let ty = self.resolve_type(type_ann);
                let mut sym =
                    Symbol::new(SymbolKind::Property, *key, key_range.start.line).with_type(ty);
                sym.col = key_range.start.column;
                sym.offset = key_range.start.offset;
                sym.has_explicit_type = true;
                let symbol_id = self.arena.push(sym);
                members.push(ClassMemberInfo {
                    name: Arc::from(self.interner.resolve(*key)),
                    kind: ClassMemberKind::Property,
                    is_async: false,
                    is_generator: false,
                    is_static: false,
                    is_optional: false,
                    line: key_range.start.line.saturating_sub(1),
                    col: key_range.start.column,
                    offset: key_range.start.offset,
                    ty,
                    members: Vec::new(),
                    visibility: *visibility,
                    is_abstract: false,
                    is_readonly: true,
                    is_override: false,
                    has_init: default.is_some(),
                    symbol_id: Some(symbol_id),
                    ..Default::default()
                });
            }
        }
    }
}

fn member_start(member: &ClassMember) -> u32 {
    match member {
        ClassMember::Constructor { range, .. }
        | ClassMember::Method { range, .. }
        | ClassMember::Property { range, .. }
        | ClassMember::Getter { range, .. }
        | ClassMember::Setter { range, .. }
        | ClassMember::Field { range, .. } => range.start.offset,
    }
}
