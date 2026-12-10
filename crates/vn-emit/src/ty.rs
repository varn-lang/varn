mod lower;
mod resolve;
mod signature;
mod union;

pub use lower::{lower_primitive, lower_type, prime, NULL_TY};
pub use resolve::{NameResolver, NoNames};
pub use signature::lower_signature;
