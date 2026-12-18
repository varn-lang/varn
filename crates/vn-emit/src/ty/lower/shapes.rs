use super::*;

pub(super) fn lower_nominal_shape(
    index: usize,
    shape: &vn_sem::output::ResolvedShape,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let shape_ty: fn(vn_tir::ShapeId) -> BackendTy = match shape.kind {
        vn_sem::output::ShapeKind::Interface => interface_shape,
        vn_sem::output::ShapeKind::Record => BackendTy::Record,
    };
    if let Some(id) = tt.named_shape(index) {
        return shape_ty(id);
    }
    let id = tt.reserve_named_shape(index, shape.name.clone(), shape.interface.clone());
    let fields = shape
        .fields
        .iter()
        .map(|p| vn_tir::ShapeField {
            name: p.name.clone(),
            ty: lower_type(&p.ty, table, interner, tt, names),
            optional: p.is_optional,
            readonly: p.is_readonly,
        })
        .collect();
    tt.fill_named_shape(id, fields);
    shape_ty(id)
}

pub(super) fn is_plain_shape(members: &[vn_sem::types::ObjectTypeMember]) -> bool {
    use vn_sem::types::ObjectTypeMember as Member;
    members.iter().all(|m| match m {
        Member::Property { .. } | Member::Method { .. } => true,
        Member::Callable { .. } => false,
    })
}

pub(super) fn shape_fields(
    members: &[vn_sem::types::ObjectTypeMember],
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> Vec<vn_tir::ShapeField> {
    use vn_sem::types::ObjectTypeMember as Member;
    let mut fields = Vec::with_capacity(members.len());
    for member in members {
        match member {
            Member::Property {
                name,
                ty,
                optional,
                readonly,
            } => fields.push(vn_tir::ShapeField {
                name: name.clone(),
                ty: lower_type(&Type::resolved(*ty), table, interner, tt, names),
                optional: *optional,
                readonly: *readonly,
            }),
            Member::Method {
                name,
                params,
                return_type,
                optional,
                ..
            } => fields.push(vn_tir::ShapeField {
                name: name.clone(),
                ty: BackendTy::Fn(lower_signature(
                    params,
                    *return_type,
                    table,
                    interner,
                    tt,
                    names,
                )),
                optional: *optional,
                readonly: true,
            }),
            Member::Callable { .. } => {}
        }
    }
    fields
}

pub(super) fn lower_shape(
    members: &[vn_sem::types::ObjectTypeMember],
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
    shape_ty: fn(vn_tir::ShapeId) -> BackendTy,
) -> BackendTy {
    if !is_plain_shape(members) {
        return BackendTy::Dynamic(DynReason::IndexSignature);
    }
    let fields = shape_fields(members, table, interner, tt, names);
    shape_ty(tt.intern_shape(fields))
}
