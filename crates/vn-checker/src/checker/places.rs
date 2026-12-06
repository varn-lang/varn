use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolId;
use vn_sem::types::{ClassMemberKind, DeclKind, ObjectTypeMember, Type, TypeContext};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    pub(crate) root: Option<SymbolId>,
    pub(crate) path: Vec<Arc<str>>,
}

impl Place {
    pub(crate) fn symbol(id: SymbolId) -> Self {
        Self {
            root: Some(id),
            path: Vec::new(),
        }
    }
}

impl<'r> Checker<'r> {
    pub(crate) fn narrowed_type(&self, place: &Place) -> Option<Type> {
        self.narrow
            .narrowed
            .get(place)
            .and_then(|stack| stack.last())
            .copied()
    }

    pub(crate) fn place_of(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> Option<Place> {
        let arena = self.ast_arena;
        let kind = &arena.expr(expr).kind;
        if let ExprKind::Identifier { name } = kind {
            return bind
                .scopes
                .get(self.cursor.current_scope)
                .resolve(*name, &bind.scopes)
                .map(Place::symbol);
        }
        if let ExprKind::This = kind {
            return Some(Place {
                root: None,
                path: Vec::new(),
            });
        }
        if let ExprKind::Paren { expression } = kind {
            return self.place_of(rec, *expression, bind);
        }
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = kind
        else {
            return None;
        };
        let (object, property) = (*object, *property);
        let ExprKind::Identifier { name } = &arena.expr(property).kind else {
            return None;
        };
        let mut place = self.place_of(rec, object, bind)?;
        let field: Arc<str> = Arc::from(bind.interner.resolve(*name));
        let owner = self
            .infer_type(rec, object, bind)
            .non_nullified(&mut *Arc::make_mut(&mut self.ty_table));
        if !self.is_stored_field(owner, &field, bind) {
            return None;
        }
        place.path.push(field);
        Some(place)
    }

    fn is_stored_field(&mut self, owner: Type, field: &str, bind: &BindResult) -> bool {
        let (name, origin) = match self.ty_table.get(owner.0) {
            TypeKind::Record(members) => {
                return self.ty_table.get_object_members(members).iter().any(|m| {
                    matches!(m, ObjectTypeMember::Property { name, .. } if name.as_ref() == field)
                });
            }
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (
                self.resolve_bind_atom(bind, name),
                origin.map(|o| self.resolve_bind_atom(bind, o)),
            ),
            TypeKind::Primitive(_)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Intersection(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return false,
        };
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        let mut class = Some((name.to_string(), origin.map(|o| o.to_string())));
        while let Some((name, origin)) = class {
            let Some(members) = view.type_members(DeclKind::Class, &name, origin.as_deref()) else {
                return false;
            };
            let mut own = members
                .iter()
                .filter(|m| m.name.as_ref() == field && !m.is_static)
                .peekable();
            if own.peek().is_some() {
                return own.all(|m| {
                    matches!(
                        m.kind,
                        ClassMemberKind::Property | ClassMemberKind::Variable
                    )
                });
            }
            class = bind.class_parents.get(name.as_str()).map(|parent| {
                (
                    parent.name.to_string(),
                    parent.origin.as_ref().map(|o| o.to_string()),
                )
            });
        }
        false
    }

    pub(crate) fn declared_place_type(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        place: &Place,
        bind: &BindResult,
    ) -> Type {
        if let (Some(id), true) = (place.root, place.path.is_empty()) {
            return rec
                .symbol_types
                .get(&id)
                .copied()
                .or_else(|| bind.arena.get(id).ty)
                .unwrap_or(Type::Dynamic);
        }
        let held = self.narrow.narrowed.remove(place);
        self.mark_infer_env_dirty();
        let declared = self.infer_type(rec, expr, bind);
        if let Some(held) = held {
            self.narrow.narrowed.insert(place.clone(), held);
        }
        self.mark_infer_env_dirty();
        declared
    }

    pub(crate) fn narrowed_member_read(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> Option<Type> {
        if self.narrow.narrowed.keys().all(|p| p.path.is_empty()) {
            return None;
        }
        let place = self.place_of(rec, expr, bind)?;
        self.narrowed_type(&place)
    }
}
