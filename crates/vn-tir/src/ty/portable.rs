use super::TypeParamInfo;
use super::{BackendTy, DynReason, SigId, TyId, TyTable};
use crate::tables::Signature;
use vn_core::TypeLiteral;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct PortableTable {
    literal_strings: Vec<String>,
    entries: Vec<BackendTy>,
    lists: Vec<Vec<BackendTy>>,
    signatures: Vec<Signature>,
    params: Vec<TypeParamInfo>,
}

impl TyTable {
    pub fn to_portable(&self) -> PortableTable {
        PortableTable {
            literal_strings: self.literal_strings.iter().map(|s| s.to_string()).collect(),
            entries: self.entries.clone(),
            lists: self.lists.clone(),
            signatures: self.signatures.clone(),
            params: self.params.clone(),
        }
    }

    pub fn from_portable(portable: PortableTable) -> TyTable {
        let mut table = TyTable {
            literal_strings: portable
                .literal_strings
                .into_iter()
                .map(|s| std::sync::Arc::from(s.as_str()))
                .collect(),
            entries: portable.entries,
            lists: portable.lists,
            signatures: portable.signatures,
            params: portable.params,
            ..TyTable::default()
        };
        for (index, entry) in table.entries.iter().enumerate() {
            table.dedup.entry(*entry).or_insert(index as u32);
        }
        for (index, signature) in table.signatures.iter().enumerate() {
            table
                .signature_ids
                .entry(signature.clone())
                .or_insert(index as u32);
        }
        table
    }

    pub fn import_ty(&mut self, from: &TyTable, ty: BackendTy) -> Option<BackendTy> {
        match ty {
            BackendTy::Unique(id, base) => {
                let name = from.unique_name(id)?.to_owned();
                Some(BackendTy::Unique(self.intern_unique(&name), base))
            }
            BackendTy::Literal(TypeLiteral::Str(id)) => {
                let text = from.literal_str(id)?.to_owned();
                Some(BackendTy::Literal(TypeLiteral::Str(
                    self.intern_literal_str(&text),
                )))
            }
            BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never => Some(ty),
            BackendTy::Array(inner, elements) => {
                Some(BackendTy::Array(self.import_id(from, inner)?, elements))
            }
            BackendTy::Set(inner) => Some(BackendTy::Set(self.import_id(from, inner)?)),
            BackendTy::Range(bound) => Some(BackendTy::Range(self.import_id(from, bound)?)),
            BackendTy::Task(result) => Some(BackendTy::Task(self.import_id(from, result)?)),
            BackendTy::GeneratorCursor(yielded) => {
                Some(BackendTy::GeneratorCursor(self.import_id(from, yielded)?))
            }
            BackendTy::AsyncGeneratorCursor(yielded) => Some(BackendTy::AsyncGeneratorCursor(
                self.import_id(from, yielded)?,
            )),
            BackendTy::ClassObject(instance) => {
                Some(BackendTy::ClassObject(self.import_id(from, instance)?))
            }
            BackendTy::TaskHandle(result) => {
                Some(BackendTy::TaskHandle(self.import_id(from, result)?))
            }
            BackendTy::Nullable(inner) => Some(BackendTy::Nullable(self.import_id(from, inner)?)),
            BackendTy::Map(key, value) => Some(BackendTy::Map(
                self.import_id(from, key)?,
                self.import_id(from, value)?,
            )),
            BackendTy::Tuple(list) => {
                if !from.contains_list(list) {
                    return None;
                }
                let items: Option<Vec<BackendTy>> = from
                    .get_list(list)
                    .to_vec()
                    .into_iter()
                    .map(|item| self.import_ty(from, item))
                    .collect();
                Some(BackendTy::Tuple(self.intern_list(&items?)))
            }
            BackendTy::Dynamic(reason) => match reason {
                DynReason::HostBoundary
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::Opaque
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Generic
                | DynReason::Boxed
                | DynReason::Runtime => Some(ty),
                DynReason::Interface(_) | DynReason::Union(_) => None,
                DynReason::Param(id) => {
                    let info = from.param(id)?.clone();
                    Some(BackendTy::Dynamic(DynReason::Param(
                        self.intern_param(info),
                    )))
                }
            },
            BackendTy::Fn(signature) => {
                Some(BackendTy::Fn(self.import_signature(from, signature)?))
            }
            BackendTy::Class(..) | BackendTy::Enum(..) | BackendTy::Record(_) => None,
        }
    }

    fn import_signature(&mut self, from: &TyTable, id: SigId) -> Option<SigId> {
        let signature = from.signature(id)?.clone();
        let params = signature
            .params
            .into_iter()
            .map(|param| self.import_ty(from, param))
            .collect::<Option<Vec<_>>>()?;
        let return_ty = self.import_ty(from, signature.return_ty)?;
        Some(self.intern_signature(Signature {
            params,
            return_ty,
            has_rest: signature.has_rest,
        }))
    }

    fn import_id(&mut self, from: &TyTable, id: TyId) -> Option<TyId> {
        if !from.contains(id) {
            return None;
        }
        let imported = self.import_ty(from, from.get(id))?;
        Some(self.intern(imported))
    }
}
