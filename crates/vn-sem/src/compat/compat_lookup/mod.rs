mod base;
mod members;
mod named;

pub use base::{is_known_named, named_members, t};
pub use members::{class_members_match_object, object_matches_class_members};
pub use named::class_declares;
pub use named::{class_value_satisfies, compatible_named};
