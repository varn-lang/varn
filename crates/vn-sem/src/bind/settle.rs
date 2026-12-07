use crate::symbol::SymbolId;
use crate::types::DeclKind;
use crate::types::{ClassMemberInfo, ClassMemberKind, Type};
use rustc_hash::FxHashMap;

pub fn settle_members(members: &mut [ClassMemberInfo], symbol_types: &FxHashMap<SymbolId, Type>) {
    for member in members {
        match member.kind {
            ClassMemberKind::Variable => {
                if member.ty.awaits_inference()
                    && let Some(ty) = member.symbol_id.and_then(|id| symbol_types.get(&id))
                {
                    member.ty = *ty;
                }
            }
            ClassMemberKind::Type(DeclKind::Namespace) => {
                settle_members(&mut member.members, symbol_types)
            }
            ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Property
            | ClassMemberKind::Constructor
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter
            | ClassMemberKind::Type(DeclKind::Class)
            | ClassMemberKind::Type(DeclKind::Interface)
            | ClassMemberKind::Type(DeclKind::Enum) => {}
        }
    }
}
