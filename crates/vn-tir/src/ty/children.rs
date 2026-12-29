use super::{BackendTy, DynReason, TyId, TyListId, TyTable};
use rustc_hash::FxHashSet;

impl TyTable {
    pub fn for_each_child(&self, ty: BackendTy, visit: &mut impl FnMut(BackendTy)) {
        let one = |id: TyId, visit: &mut dyn FnMut(BackendTy)| {
            if self.contains(id) {
                visit(self.get(id));
            }
        };
        let many = |id: TyListId, visit: &mut dyn FnMut(BackendTy)| {
            if self.contains_list(id) {
                self.get_list(id).iter().for_each(|&item| visit(item));
            }
        };
        match ty {
            BackendTy::Array(inner, _)
            | BackendTy::Set(inner)
            | BackendTy::Range(inner)
            | BackendTy::ClassObject(inner)
            | BackendTy::GeneratorCursor(inner)
            | BackendTy::AsyncGeneratorCursor(inner)
            | BackendTy::Task(inner)
            | BackendTy::TaskHandle(inner)
            | BackendTy::Nullable(inner) => one(inner, visit),
            BackendTy::Map(key, value) => {
                one(key, visit);
                one(value, visit);
            }
            BackendTy::Tuple(list) | BackendTy::Class(_, list) | BackendTy::Enum(_, list) => {
                many(list, visit)
            }
            BackendTy::Record(shape) | BackendTy::Dynamic(DynReason::Interface(shape)) => {
                if self.contains_shape(shape) {
                    self.get_shape(shape)
                        .iter()
                        .for_each(|field| visit(field.ty));
                }
            }
            BackendTy::Fn(signature) => {
                if let Some(signature) = self.signature(signature) {
                    signature.params.iter().for_each(|&param| visit(param));
                    visit(signature.return_ty);
                }
            }
            BackendTy::Dynamic(DynReason::Union(union)) => {
                if self.contains_union(union) {
                    self.get_union(union)
                        .iter()
                        .for_each(|&member| visit(member));
                }
            }
            BackendTy::Literal(_)
            | BackendTy::Unique(..)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Generic
                | DynReason::Param(_)
                | DynReason::Opaque
                | DynReason::Boxed
                | DynReason::Runtime,
            ) => {}
        }
    }

    pub fn any_reachable(&self, root: BackendTy, found: impl Fn(BackendTy) -> bool) -> bool {
        let mut seen = FxHashSet::default();
        let mut pending = vec![root];
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty) {
                continue;
            }
            if found(ty) {
                return true;
            }
            self.for_each_child(ty, &mut |child| pending.push(child));
        }
        false
    }
}
