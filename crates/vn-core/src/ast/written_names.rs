use super::{AstTypeKind, InterfaceMember, Param, TypeNode, TypeParam};
use crate::kinds::TypeLiteral;
use crate::{Atom, TypeKind};

impl TypeNode {
    pub fn written_names(&self) -> Vec<Atom> {
        let mut names = Vec::new();
        self.collect_names(&mut names);
        names
    }

    fn collect_names(&self, out: &mut Vec<Atom>) {
        match &self.kind {
            AstTypeKind::Primitive(_) | TypeKind::This => {}
            TypeKind::Literal(literal) => match literal {
                TypeLiteral::Str(text) => out.push(*text),
                TypeLiteral::Int(_) | TypeLiteral::Bool(_) | TypeLiteral::Char(_) => {}
            },
            TypeKind::Array(element) => element.collect_names(out),
            TypeKind::Union(parts) | TypeKind::Tuple(parts) => collect_all(parts, out),
            TypeKind::Named(name, ()) | TypeKind::Unique(name, (), _) => {
                out.extend(name.segments.iter().map(|segment| segment.name));
            }
            TypeKind::Generic(name, args, ()) => {
                out.extend(name.segments.iter().map(|segment| segment.name));
                collect_all(args, out);
            }
            TypeKind::Fn((params, result)) => {
                for param in params {
                    out.extend(param.name);
                    param.ty.collect_names(out);
                }
                result.collect_names(out);
            }
            TypeKind::Record(members) => {
                for member in members {
                    member.collect_names(out);
                }
            }
            TypeKind::Interface(never) => match *never {},
            TypeKind::EnumVariant {
                enum_name,
                variant_name,
                type_args,
                payload_ty,
            } => {
                out.extend([*enum_name, *variant_name]);
                collect_all(type_args, out);
                payload_ty.collect_names(out);
            }
            TypeKind::TypePredicate {
                parameter_name,
                target_type,
                asserts: _,
            } => {
                out.push(*parameter_name);
                target_type.collect_names(out);
            }
        }
    }
}

fn collect_all(nodes: &[TypeNode], out: &mut Vec<Atom>) {
    for node in nodes {
        node.collect_names(out);
    }
}

impl InterfaceMember {
    fn collect_names(&self, out: &mut Vec<Atom>) {
        match self {
            InterfaceMember::Property { key, type_ann, .. } => {
                out.push(*key);
                type_ann.collect_names(out);
            }
            InterfaceMember::Method {
                key,
                type_params,
                params,
                return_type,
                ..
            } => {
                out.push(*key);
                for param in type_params {
                    param.collect_names(out);
                }
                for param in params {
                    param.collect_names(out);
                }
                if let Some(result) = return_type {
                    result.collect_names(out);
                }
            }
            InterfaceMember::Callable {
                params,
                return_type,
                ..
            } => {
                for param in params {
                    param.collect_names(out);
                }
                return_type.collect_names(out);
            }
        }
    }
}

impl TypeParam {
    fn collect_names(&self, out: &mut Vec<Atom>) {
        out.push(self.name);
        for bound in self.constraint.iter().chain(&self.default) {
            bound.collect_names(out);
        }
    }
}

impl Param {
    fn collect_names(&self, out: &mut Vec<Atom>) {
        out.extend(self.pattern.bound_names());
        if let Some(written) = &self.type_ann {
            written.collect_names(out);
        }
    }
}
