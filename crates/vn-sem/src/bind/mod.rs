pub use crate::types::TypeContext;

mod extension_labels;
pub mod receiver_pattern;
mod settle;
mod view;
pub use extension_labels::{extension_label, extension_names, extension_pattern, ExtensionName};
pub use receiver_pattern::{ExtensionCandidate, ReceiverPattern};
pub use settle::settle_members;
pub use view::BindView;

mod extensions;
mod members;
mod pending;
mod result;

pub use extensions::Extensions;
pub use members::{TypeMembers, VariantFields};
pub use pending::PendingEnrich;
pub use result::{
    BindResult, ClassParent, GenericTypeUse, NamespaceImport, NamespaceMember, SharedWrites,
    VariantLayout, WildcardImport, WildcardMember,
};
