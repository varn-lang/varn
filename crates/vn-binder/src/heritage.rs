use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind, TypeNode};
use vn_core::TypeKind;
use vn_sem::bind::ClassParent;
use vn_sem::types::Type;

impl<'r> super::Binder<'r> {
    pub(crate) fn record_interfaces(&mut self, owner: &Arc<str>, nodes: &[TypeNode]) {
        let edges: Vec<ClassParent> = nodes
            .iter()
            .filter_map(|node| self.heritage_edge(node))
            .collect();
        if !edges.is_empty() {
            self.class_interfaces.insert(owner.clone(), edges);
        }
    }

    pub(crate) fn heritage_type(&mut self, expr: ExprId) -> Type {
        let Some(path) = self.dotted_path(expr) else {
            return Type::Unknown;
        };
        if path.len() == 1 {
            return self.infer_expr_type_self(expr);
        }
        let mut table = std::mem::take(std::sync::Arc::make_mut(&mut self.ty_table));
        let found = vn_sem::resolve::qualified_type(&path, Some(&self.types_here()), &mut table);
        self.ty_table = std::sync::Arc::new(table);
        found.unwrap_or(Type::Unknown)
    }

    fn dotted_path(&self, expr: ExprId) -> Option<Vec<Arc<str>>> {
        let node = self.ast_arena.expr(expr);
        if let ExprKind::Identifier { name } = node.kind {
            return Some(vec![Arc::from(self.interner.resolve(name))]);
        }
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = node.kind
        else {
            return None;
        };
        let mut path = self.dotted_path(object)?;
        path.extend(self.dotted_path(property)?);
        Some(path)
    }

    fn heritage_edge(&mut self, node: &TypeNode) -> Option<ClassParent> {
        let ty = self.resolve_type(node);
        let (name, origin, args) = match self.ty_table.get(ty.0) {
            TypeKind::Named(name, origin) => (name, origin, Vec::new()),
            TypeKind::Generic(name, args, origin) => {
                let args = self
                    .ty_table
                    .get_list(args)
                    .iter()
                    .map(|id| Type::resolved(*id))
                    .collect();
                (name, origin, args)
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return None,
        };
        let origin = origin
            .map(|o| self.name_text(o))
            .filter(|o| o.as_ref() != self.source_file.as_ref());
        Some(ClassParent {
            name: self.name_text(name),
            origin,
            args,
        })
    }
}
