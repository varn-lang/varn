use super::arena::{AstArena, ExprId};
use super::expr::{Arg, ExprKind};
use super::types::Decorator;
use crate::atom::{Atom, AtomInterner};
use crate::source::SourceRange;

pub enum BuiltinDecorator {
    Deprecated {
        message: Option<String>,
        replaced_by: Option<String>,
    },
    Pure,
    Inline,
    Test,
    Decodes {
        op: String,
    },
    Parallel,
}

pub struct BuiltinMatch {
    pub range: SourceRange,
    pub result: Option<Result<BuiltinDecorator, String>>,
}

fn head_atom(arena: &AstArena, id: ExprId) -> Option<Atom> {
    match &arena.expr(id).kind {
        ExprKind::Identifier { name } => Some(*name),
        ExprKind::Call { .. }
        | ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::StrLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ImportMeta(_)
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Logical { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Member { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Pipeline { .. }
        | ExprKind::Range { .. }
        | ExprKind::NonNull { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    }
}

pub fn decorator_parts(arena: &AstArena, id: ExprId) -> Option<(Atom, Option<&[Arg]>)> {
    match &arena.expr(id).kind {
        ExprKind::Identifier { name } => Some((*name, None)),
        ExprKind::Call { callee, args, .. } => {
            Some((head_atom(arena, *callee)?, Some(args.as_slice())))
        }
        ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::StrLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ImportMeta(_)
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Logical { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Member { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Pipeline { .. }
        | ExprKind::Range { .. }
        | ExprKind::NonNull { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    }
}

pub fn decorator_head(arena: &AstArena, interner: &AtomInterner, d: &Decorator) -> Option<Atom> {
    let (head, _) = decorator_parts(arena, d.expression)?;
    let name = interner.resolve(head);
    super::decorator_kind::BuiltinDecoratorKind::of(name)
        .is_some()
        .then_some(head)
}

pub fn is_builtin(arena: &AstArena, interner: &AtomInterner, d: &Decorator) -> bool {
    is_host_label(arena, interner, d)
        || match_builtin(arena, interner, std::slice::from_ref(d))
            .into_iter()
            .any(|m| m.result.is_some())
}

pub fn wraps_at_runtime(
    arena: &AstArena,
    interner: &AtomInterner,
    decorators: &[Decorator],
) -> bool {
    decorators.iter().any(|d| !is_builtin(arena, interner, d))
}

fn str_arg(arena: &AstArena, id: ExprId) -> Option<String> {
    match &arena.expr(id).kind {
        ExprKind::StrLiteral { value } => Some(value.clone()),
        ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Identifier { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::ImportMeta(_)
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Logical { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Member { .. }
        | ExprKind::Call { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Pipeline { .. }
        | ExprKind::Range { .. }
        | ExprKind::NonNull { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    }
}

fn positional_strs(arena: &AstArena, args: &[Arg]) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(args.len());
    for a in args {
        let Arg::Positional(e) = a else {
            return None;
        };
        out.push(str_arg(arena, *e)?);
    }
    Some(out)
}

const DEPRECATED_USAGE: &str =
    "`@deprecated` takes an optional string message and an optional `replacedBy: \"name\"`";

fn deprecated_args(arena: &AstArena, args: Option<&[Arg]>) -> Result<BuiltinDecorator, String> {
    let mut message = None;
    let mut replaced_by = None;
    for (position, arg) in args.unwrap_or_default().iter().enumerate() {
        match arg {
            Arg::Positional(e) if position == 0 && message.is_none() => {
                message = Some(str_arg(arena, *e).ok_or_else(|| DEPRECATED_USAGE.to_string())?);
            }
            Arg::Named { label, value } if label == "replacedBy" && replaced_by.is_none() => {
                let name = str_arg(arena, *value).ok_or_else(|| DEPRECATED_USAGE.to_string())?;
                if name.is_empty() {
                    return Err("`replacedBy` must name the replacement".to_string());
                }
                replaced_by = Some(name);
            }
            Arg::Positional(_) | Arg::Spread(_) | Arg::Named { .. } => {
                return Err(DEPRECATED_USAGE.to_string());
            }
        }
    }
    Ok(BuiltinDecorator::Deprecated {
        message,
        replaced_by,
    })
}

pub fn match_builtin(
    arena: &AstArena,
    interner: &AtomInterner,
    decorators: &[Decorator],
) -> Vec<BuiltinMatch> {
    let mut out = Vec::new();
    for d in decorators {
        let Some((head, args)) = decorator_parts(arena, d.expression) else {
            out.push(BuiltinMatch {
                range: d.range,
                result: None,
            });
            continue;
        };
        let head = interner.resolve(head);
        let Some(kind) = super::decorator_kind::BuiltinDecoratorKind::of(head) else {
            out.push(BuiltinMatch {
                range: d.range,
                result: None,
            });
            continue;
        };
        use super::decorator_kind::BuiltinDecoratorKind as K;
        let result = match kind {
            K::Deprecated => deprecated_args(arena, args),
            K::Pure => match args {
                None | Some([]) => Ok(BuiltinDecorator::Pure),
                Some(_) => Err("`@pure` takes no arguments".to_string()),
            },
            K::Inline => match args {
                None | Some([]) => Ok(BuiltinDecorator::Inline),
                Some(_) => Err("`@inline` takes no arguments".to_string()),
            },
            K::Parallel => match args {
                None | Some([]) => Ok(BuiltinDecorator::Parallel),
                Some(_) => Err("`@parallel` takes no arguments".to_string()),
            },
            K::Decodes => match args {
                Some([single]) => match single {
                    Arg::Positional(e) => match str_arg(arena, *e) {
                        Some(op) if crate::runtime_ops::RuntimeOp::of(&op).is_some() => {
                            Ok(BuiltinDecorator::Decodes { op })
                        }
                        Some(op) => Err(format!(
                            "`@decodes` unknown op `{op}`; expected one of: {}",
                            crate::runtime_ops::RuntimeOp::ALL
                                .map(crate::runtime_ops::RuntimeOp::name)
                                .join(", ")
                        )),
                        None => Err("`@decodes` takes exactly one string op".to_string()),
                    },
                    Arg::Spread(_) | Arg::Named { .. } => {
                        Err("`@decodes` takes exactly one string op".to_string())
                    }
                },
                Some(_) | None => Err("`@decodes` takes exactly one string op".to_string()),
            },
            K::Test => match args {
                None | Some([]) => Ok(BuiltinDecorator::Test),
                Some(_) => Err("`@test` takes no arguments".to_string()),
            },
        };
        out.push(BuiltinMatch {
            range: d.range,
            result: Some(result),
        });
    }
    out
}

pub fn is_host_label(arena: &AstArena, interner: &AtomInterner, d: &Decorator) -> bool {
    decorator_parts(arena, d.expression).is_some_and(|(head, _)| {
        let name = interner.resolve(head);
        name == crate::sandbox::CAPABILITY_LABEL || name == crate::errors::THROWS_LABEL
    })
}

pub fn throws_labels(
    arena: &AstArena,
    interner: &AtomInterner,
    decorators: &[Decorator],
) -> Result<Vec<String>, String> {
    let malformed = || "`@throws` takes error class names".to_string();
    let mut out: Vec<String> = Vec::new();
    for decorator in decorators {
        let Some((head, args)) = decorator_parts(arena, decorator.expression) else {
            continue;
        };
        if interner.resolve(head) != crate::errors::THROWS_LABEL {
            continue;
        }
        let args = args.filter(|args| !args.is_empty()).ok_or_else(malformed)?;
        for arg in args {
            let Arg::Positional(e) = arg else {
                return Err(malformed());
            };
            let name = head_atom(arena, *e).ok_or_else(malformed)?;
            let name = interner.resolve(name).to_string();
            if crate::ErrorClass::of(&name).is_none() {
                return Err(format!(
                    "`@throws({name})`: `{name}` is not an error class of the canonical tables"
                ));
            }
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

pub fn capability_labels(
    arena: &AstArena,
    interner: &AtomInterner,
    decorators: &[Decorator],
) -> Result<Option<Vec<String>>, String> {
    let malformed = || "`@capability` takes string domains".to_string();
    let mut labelled = false;
    let mut out = Vec::new();
    for decorator in decorators {
        let Some((head, args)) = decorator_parts(arena, decorator.expression) else {
            continue;
        };
        if interner.resolve(head) != crate::sandbox::CAPABILITY_LABEL {
            continue;
        }
        labelled = true;
        let domains = args
            .and_then(|args| positional_strs(arena, args))
            .ok_or_else(malformed)?;
        for domain in domains {
            if crate::sandbox::Capability::of(&domain).is_none() {
                return Err(format!("unknown capability `{domain}`"));
            }
            if !out.contains(&domain) {
                out.push(domain);
            }
        }
    }
    out.sort();
    Ok(labelled.then_some(out))
}

pub struct GenericShape<'a> {
    pub type_params: &'a [super::TypeParam],
    pub params: &'a [super::Param],
    pub decorators: &'a [super::Decorator],
    pub is_declare: bool,
}

impl<'a> From<&'a super::FunctionDecl> for GenericShape<'a> {
    fn from(f: &'a super::FunctionDecl) -> Self {
        Self {
            type_params: &f.type_params,
            params: &f.params,
            decorators: &f.decorators,
            is_declare: f.modifiers.is_declare,
        }
    }
}

pub fn takes_type_args(shape: GenericShape<'_>, arena: &AstArena, interner: &AtomInterner) -> bool {
    takes_type_args_within(shape, false, arena, interner)
}

pub fn takes_type_args_within(
    shape: GenericShape<'_>,
    outer_generic: bool,
    arena: &AstArena,
    interner: &AtomInterner,
) -> bool {
    (!shape.type_params.is_empty() || outer_generic)
        && !shape.is_declare
        && shape
            .decorators
            .iter()
            .all(|d| is_builtin(arena, interner, d))
        && !match_builtin(arena, interner, shape.decorators)
            .into_iter()
            .any(|m| matches!(m.result, Some(Ok(BuiltinDecorator::Parallel))))
}
