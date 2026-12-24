use proc_macro2::TokenStream as TS2;
use quote::{format_ident, quote};
use syn::Ident;

#[derive(Clone)]
pub(crate) enum Mapped {
    Int,
    Float,
    Narrow(vn_core::NumKind),
    Bool,
    Char,
    Str,

    StrRecv,
    Array,
    List(Box<Mapped>),
    Dynamic,
    Void,
    Opt(Box<Mapped>),
}

impl Mapped {
    pub(crate) fn num(kind: vn_core::NumKind) -> Self {
        match kind {
            vn_core::NumKind::Int(vn_core::IntKind::I64) => Self::Int,
            vn_core::NumKind::Float(vn_core::FloatKind::F64) => Self::Float,
            narrow @ (vn_core::NumKind::Int(_) | vn_core::NumKind::Float(_)) => {
                Self::Narrow(narrow)
            }
        }
    }

    pub(crate) fn of(ty: &vn_contract::ContractTy) -> Self {
        use vn_contract::ContractTy as T;
        match ty {
            T::Num(kind) => Self::num(*kind),
            T::Bool => Self::Bool,
            T::Char => Self::Char,
            T::Str => Self::Str,
            T::Void => Self::Void,
            T::Opt(inner) => Self::Opt(Box::new(Self::of(inner))),
            T::Array(inner) => match Self::of(inner) {
                element @ (Self::Int
                | Self::Float
                | Self::Narrow(_)
                | Self::Bool
                | Self::Char
                | Self::Str) => Self::List(Box::new(element)),
                Self::StrRecv
                | Self::Array
                | Self::List(_)
                | Self::Dynamic
                | Self::Void
                | Self::Opt(_) => Self::Array,
            },
            T::Null
            | T::Never
            | T::BigInt
            | T::Decimal
            | T::Dynamic
            | T::Tuple(_)
            | T::Union(_)
            | T::Generic(..)
            | T::Named(_)
            | T::Fn
            | T::Other => Self::Dynamic,
        }
    }
}

fn primitive_mapped(name: &str) -> Option<Mapped> {
    use vn_core::LangPrimitive as P;
    match P::of(name)? {
        P::Num(kind) => Some(Mapped::num(kind)),
        P::Bool => Some(Mapped::Bool),
        P::Char => Some(Mapped::Char),
        P::Str => Some(Mapped::Str),
        P::Void => Some(Mapped::Void),
        P::Null | P::BigInt | P::Decimal | P::Never | P::Unknown | P::Undetermined | P::Error => {
            None
        }
    }
}

pub(super) fn rust_num(kind: vn_core::NumKind) -> TS2 {
    use vn_core::{FloatKind, IntKind, NumKind};
    match kind {
        NumKind::Int(IntKind::I8) => quote!(i8),
        NumKind::Int(IntKind::I16) => quote!(i16),
        NumKind::Int(IntKind::I32) => quote!(i32),
        NumKind::Int(IntKind::I64) => quote!(i64),
        NumKind::Int(IntKind::U8) => quote!(u8),
        NumKind::Int(IntKind::U16) => quote!(u16),
        NumKind::Int(IntKind::U32) => quote!(u32),
        NumKind::Int(IntKind::U64) => quote!(u64),
        NumKind::Float(FloatKind::F32) => quote!(f32),
        NumKind::Float(FloatKind::F64) => quote!(f64),
    }
}

pub(super) fn receiver_mapped(class: &str) -> Mapped {
    if class == vn_core::BuiltinType::Array.name() {
        return Mapped::Array;
    }
    match primitive_mapped(class) {
        Some(Mapped::Str) => Mapped::StrRecv,
        Some(m) => m,
        None => Mapped::Dynamic,
    }
}

pub(super) fn param_ty(m: &Mapped) -> TS2 {
    match m {
        Mapped::Int => quote!(i64),
        Mapped::Float => quote!(f64),
        Mapped::Narrow(kind) => rust_num(*kind),
        Mapped::Bool => quote!(bool),
        Mapped::Char => quote!(char),
        Mapped::Str => quote!(&str),

        Mapped::StrRecv => quote!(&::vn_types::TextArg<'_>),
        Mapped::Array => quote!(::vn_types::VnArray),
        Mapped::List(element) => {
            let element = element_ty(element);
            quote!(::std::vec::Vec<#element>)
        }
        Mapped::Dynamic => quote!(::vn_types::VmValue),
        Mapped::Void => quote!(()),
        Mapped::Opt(inner) => {
            let i = param_ty(inner);
            quote!(::core::option::Option<#i>)
        }
    }
}

pub(super) fn owned_ty(m: &Mapped) -> TS2 {
    match m {
        Mapped::Str | Mapped::StrRecv => quote!(::vn_types::TextArg<'_>),
        Mapped::Opt(inner) => {
            let i = owned_ty(inner);
            quote!(::core::option::Option<#i>)
        }
        Mapped::Int
        | Mapped::Float
        | Mapped::Narrow(_)
        | Mapped::Bool
        | Mapped::Char
        | Mapped::Array
        | Mapped::List(_)
        | Mapped::Dynamic
        | Mapped::Void => param_ty(m),
    }
}

pub(super) fn decode_arg(binding: &Ident, m: &Mapped, arg: &TS2) -> TS2 {
    let owned = owned_ty(m);
    if borrows_text(m) {
        let slot = format_ident!("{}_slot", binding);
        return quote! {
            let mut #slot = ::vn_types::TextSlot::default();
            let #binding = <#owned as ::vn_types::marshal::FromArg>::from_arg(
                ctx,
                #arg.unwrap_or(const { &::vn_types::VmValue::null() }),
                &mut #slot,
            )?;
        };
    }
    quote! {
        let #binding = <#owned as ::vn_types::marshal::FromVm>::from_vm(
            ctx,
            #arg.copied().unwrap_or(::vn_types::VmValue::null()),
        )?;
    }
}

fn borrows_text(m: &Mapped) -> bool {
    match m {
        Mapped::Str | Mapped::StrRecv => true,
        Mapped::Opt(inner) => borrows_text(inner),
        Mapped::Int
        | Mapped::Float
        | Mapped::Narrow(_)
        | Mapped::Bool
        | Mapped::Char
        | Mapped::Array
        | Mapped::List(_)
        | Mapped::Dynamic
        | Mapped::Void => false,
    }
}

pub(super) fn ret_ty(m: &Mapped) -> TS2 {
    match m {
        Mapped::Str => quote!(impl ::vn_types::marshal::IntoVm + use<>),
        Mapped::Array => quote!(impl ::vn_types::marshal::IntoVm + use<>),
        Mapped::List(_) => quote!(impl ::vn_types::marshal::IntoVm + use<>),
        Mapped::Opt(inner) => {
            let i = ret_ty(inner);
            quote!(::core::option::Option<#i>)
        }
        Mapped::Int
        | Mapped::Float
        | Mapped::Narrow(_)
        | Mapped::Bool
        | Mapped::Char
        | Mapped::StrRecv
        | Mapped::Dynamic
        | Mapped::Void => param_ty(m),
    }
}

pub(super) fn call_expr(binding: &Ident, m: &Mapped) -> TS2 {
    match m {
        Mapped::Str => quote!(#binding.as_str()),

        Mapped::StrRecv => quote!(&#binding),
        Mapped::Opt(inner) if matches!(**inner, Mapped::Str) => {
            quote!(#binding.as_ref().map(|s| s.as_str()))
        }
        Mapped::Int
        | Mapped::Float
        | Mapped::Narrow(_)
        | Mapped::Bool
        | Mapped::Char
        | Mapped::Array
        | Mapped::List(_)
        | Mapped::Dynamic
        | Mapped::Void
        | Mapped::Opt(_) => quote!(#binding),
    }
}

fn element_ty(m: &Mapped) -> TS2 {
    match m {
        Mapped::Str | Mapped::StrRecv => quote!(::std::string::String),
        Mapped::Int
        | Mapped::Float
        | Mapped::Narrow(_)
        | Mapped::Bool
        | Mapped::Char
        | Mapped::Array
        | Mapped::List(_)
        | Mapped::Dynamic
        | Mapped::Void
        | Mapped::Opt(_) => param_ty(m),
    }
}

pub(super) fn field_kind_tokens(field: Option<vn_core::FieldKind>) -> TS2 {
    match field {
        Some(vn_core::FieldKind { kind, nullable }) => {
            let variant = format_ident!("{}", format!("{kind:?}"));
            quote! {
                Some(::vn_core::FieldKind {
                    kind: ::vn_core::RuntimeKind::#variant,
                    nullable: #nullable,
                })
            }
        }
        None => quote! { None },
    }
}
