pub mod abi;
mod accessor;
pub mod array_storage;
pub mod ast;
pub mod atom;
pub mod capability;
pub mod char_step;
pub mod cpu_level;
pub mod debug_flags;
pub mod diagnostics;
pub mod doc;
pub mod edition;
pub mod env;
pub mod errors;
pub mod extension_names;
pub mod ffi_kind;
pub mod file_ext;
pub mod fingerprint;
pub mod foreign_forms;
pub mod identifier;
mod identity_type;
pub mod interface_key;
pub mod intrinsic_ops;
pub mod intrinsics;
pub mod kinds;
pub mod lang_type;
pub mod layout;
pub mod linked_names;
mod member_def;
pub mod miss_log;
pub mod module_id;
mod named_enum;
pub mod num_kind;
pub mod numeric;
pub mod numeric_big;
pub mod numeric_conv;
pub mod op_id;
pub mod opcode;
pub mod ops;
pub mod paths;
pub mod record_layout;
pub mod regex_pattern;
pub mod runtime_kind;
pub mod runtime_ops;
pub mod sandbox;
pub mod source;
pub mod std_errors;
pub mod term;
pub mod text_repr;
pub mod token;
pub mod trivia;
pub mod type_desc;
mod value_form;
pub mod variance;
pub mod well_known;
pub mod writeback;

pub use array_storage::ArrayStorage;
pub use ast::AstId;
pub use atom::{Atom, AtomInterner};
pub use doc::DocComment;
pub use edition::{Edition, EditionError};
pub use errors::{ErrorClass, RuntimeErrorKind};
pub use ffi_kind::FfiKind;
pub use foreign_forms::ForeignForm;
pub use std_errors::{ErrorField, StdErrorClass};

pub use diagnostics::{
    Applicability, Diagnostic, DiagnosticBag, DiagnosticKind, ErrorCode, RelatedInformation,
    Suggestion,
};
pub use identity_type::IdentityType;
pub use kinds::TypeKind;
pub use kinds::TypeLiteral;
pub use lang_type::{
    is_lang_type, BuiltinType, CoreSequence, CoreSum, EndpointType, LangConstraint, LangPrimitive,
    TYPE_ALIASES_MODULE,
};
pub use opcode::OpCode;
pub use ops::{BinOp, UnOp};
pub use source::{SourceLocation, SourceRange};

pub use accessor::AccessorKind;
pub use intrinsics::{MemberKey, MetaKey};
pub use member_def::MemberDef;
pub use module_id::{ImportSpecifier, ModuleId, ModuleKind};
pub use num_kind::{FloatKind, IntKind, NumKind};
pub use numeric::{
    add_int, binary_operand_kind, capped_exponent, ceil_div_int, checked_int, clamp_index, div_int,
    f32_to_string, fixed_digits, float_order, float_to_fixed, float_to_string, floor_div_int, fmax,
    fmin, fsign, mod_int, mul_int, neg_int, pow_float, pow_int, rem_int, shl_int, shr_int,
    slice_range, sub_int, u64_binary, ushr_int, write_f32, write_float, IntDivFault,
    NumericOperand, ShortDecimal, U64Fault, U64Outcome, FIXED_MAX_DIGITS, INT_MAX, INT_MIN,
    MAX_ALLOC_BYTES, MAX_ARRAY_LEN, MAX_STR_BYTES, SHIFT_MAX,
};
pub use numeric_conv::{
    float_to_int_exact, float_trunc_to_int, ExactFault, NumericDomain, ValueConv,
};
pub use runtime_kind::{FieldAccess, FieldKind, RuntimeKind};
pub use term::{chalk, chalk_fmt, Chalk};
pub use token::{ParsedNumber, Token, TokenKind, WordClass};
pub use trivia::{Trivia, TriviaKind};
pub use type_desc::{ClassRef, TypeDesc};
pub use value_form::{KindQuery, ValueForm};
pub use variance::Variance;

pub const HOST_API_VERSION: u32 = 3;

pub const UNKNOWN: &str = "unknown";

pub const DEEP_STACK_BYTES: usize = 64 << 20;

pub const TYPE_ARGS_BINDING: &str = "$types";

pub fn type_args_scope_binding(scope: usize) -> String {
    format!("{TYPE_ARGS_BINDING}@{scope}")
}
