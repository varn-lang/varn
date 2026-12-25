mod aliases;
mod compound;
mod contexts;
mod declared;
mod functions;
mod names;
mod nominal;
pub use nominal::{complete_arguments, nominal_origin};
mod objects;
mod qualified;
mod scalar;

use crate::types::{CheckerTyTable, Type, TypeContext};
use vn_core::ast::TypeNode;
use vn_core::TypeKind;

pub use aliases::{expand_alias, resolve_primitive};

pub use declared::{complete_with, declared_alias, declared_type_params, params_of, TypeParamList};
pub use qualified::{module_named, qualified_type};

pub fn resolve_type_node(
    node: &TypeNode,
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Type {
    let default_interner = vn_core::AtomInterner::new();
    let interner = ctx.and_then(|c| c.interner()).unwrap_or(&default_interner);
    match &node.kind {
        TypeKind::Primitive(vn_core::LangPrimitive::Num(k)) => Type::num(*k),
        TypeKind::Primitive(vn_core::LangPrimitive::Decimal) => Type::Decimal,
        TypeKind::Primitive(vn_core::LangPrimitive::BigInt) => Type::BigInt,
        TypeKind::Primitive(vn_core::LangPrimitive::Str) => Type::Str,
        TypeKind::Primitive(vn_core::LangPrimitive::Char) => Type::Char,
        TypeKind::Primitive(vn_core::LangPrimitive::Bool) => Type::Bool,
        TypeKind::Primitive(vn_core::LangPrimitive::Void) => Type::Void,
        TypeKind::Primitive(vn_core::LangPrimitive::Null) => Type::Null,
        TypeKind::Primitive(vn_core::LangPrimitive::Never) => Type::Never,
        TypeKind::Primitive(vn_core::LangPrimitive::Unknown) => Type::Unknown,
        TypeKind::Primitive(vn_core::LangPrimitive::Undetermined) => Type::Undetermined,
        TypeKind::Primitive(vn_core::LangPrimitive::Error) => Type::Error,
        TypeKind::This => Type::This,
        TypeKind::Literal(l) => scalar::resolve_literal_type(*l, ctx, interner, table),
        TypeKind::Array(inner) => compound::resolve_array_type(inner, ctx, table),
        TypeKind::Union(members) => compound::resolve_union_type(members, ctx, table),
        TypeKind::Generic(path, args, ()) => {
            nominal::resolve_generic_type(path, args, ctx, interner, table)
        }
        TypeKind::Named(path, ()) => nominal::resolve_named_type(path, ctx, interner, table),
        TypeKind::Unique(path, (), base) => Type::unique(
            &path.dotted(interner),
            ctx.and_then(|c| c.source_file()),
            *base,
            table,
        ),
        TypeKind::Fn((params, ret)) => {
            functions::resolve_fn_type(params, ret, ctx, interner, table)
        }
        TypeKind::Record(members) => {
            let members = objects::resolve_object_members(members, ctx, interner, table);
            Type::record(members, table)
        }
        TypeKind::Interface(never) => match *never {},
        TypeKind::Tuple(elements) => {
            let ids: Vec<_> = elements
                .iter()
                .map(|e| resolve_type_node(e, ctx, table).0)
                .collect();
            let list = table.intern_list(&ids);
            Type::resolved(table.intern(TypeKind::Tuple(list)))
        }
        TypeKind::EnumVariant {
            enum_name,
            variant_name,
            type_args,
            payload_ty,
        } => {
            let args: Vec<_> = type_args
                .iter()
                .map(|a| resolve_type_node(a, ctx, table).0)
                .collect();
            let type_args = table.intern_list(&args);
            let payload_ty = resolve_type_node(payload_ty, ctx, table).0;
            Type::resolved(table.intern(TypeKind::EnumVariant {
                enum_name: *enum_name,
                variant_name: *variant_name,
                type_args,
                payload_ty,
            }))
        }
        TypeKind::TypePredicate {
            parameter_name,
            target_type,
            asserts,
        } => {
            let target = resolve_type_node(target_type, ctx, table);
            let interned = table.intern(TypeKind::TypePredicate {
                parameter_name: *parameter_name,
                target_type: target.0,
                asserts: *asserts,
            });
            Type::resolved(interned)
        }
    }
}
