use super::class_key::member_key_name;
use crate::error::PResult;
use crate::stream::TokenStream;
use crate::types::{parse_type, parse_type_params};
use vn_core::ast::decl::Decl;
use vn_core::ast::{
    InterfaceDecl, InterfaceMember, NamespaceDecl, QualifiedName, StmtKind, TypeAliasDecl,
    TypeNode, TypeParam,
};
use vn_core::{Atom, ErrorCode, LangPrimitive, TokenKind, TypeKind};

pub fn parse_interface_decl(s: &mut TokenStream) -> PResult<InterfaceDecl> {
    let range = s.range();
    s.expect(TokenKind::Interface)?;
    let id_offset = s.range().start.offset;
    let id = s.expect_id()?;
    let type_params = if s.check(TokenKind::LAngle) {
        parse_type_params(s)?
    } else {
        vec![]
    };
    let extends = if s.eat(TokenKind::Extends) {
        let mut e = vec![parse_type(s)?];
        while s.eat(TokenKind::Comma) {
            e.push(parse_type(s)?);
        }
        e
    } else {
        vec![]
    };

    s.expect(TokenKind::LBrace)?;
    let mut body = vec![];
    while !s.check(TokenKind::RBrace) && !s.is_eof() {
        s.eat(TokenKind::Semicolon);
        if s.check(TokenKind::RBrace) {
            break;
        }
        body.push(parse_interface_member(s, MemberContext::Contract)?);
    }
    s.expect(TokenKind::RBrace)?;

    let full_range = s.span_from(range);
    Ok(InterfaceDecl {
        id,
        id_offset,
        ast_id: s.next_ast_id(),
        type_params,
        extends,
        body,
        range: full_range,
    })
}

fn is_member_modifier(s: &TokenStream, word: TokenKind) -> bool {
    s.check(word)
        && !matches!(
            s.peek_kind(1),
            TokenKind::Colon | TokenKind::Question | TokenKind::LParen | TokenKind::LAngle
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MemberContext {
    Contract,
    Record,
}

pub fn parse_interface_member(
    s: &mut TokenStream,
    context: MemberContext,
) -> PResult<InterfaceMember> {
    let mem_range = s.range();
    let mutable = match context {
        MemberContext::Record => {
            if is_member_modifier(s, TokenKind::Readonly) || is_member_modifier(s, TokenKind::Mut) {
                let at = s.range();
                s.push_error(
                    "a field of a record type takes no modifier: its mutability is that of the binding, `let` or `const`"
                        .to_owned(),
                    at,
                );
                s.advance();
            }
            false
        }
        MemberContext::Contract => {
            if is_member_modifier(s, TokenKind::Readonly) {
                let at = s.range();
                s.push_error(
                    "interface properties are read-only by default; write `mut` for a writable one"
                        .to_owned(),
                    at,
                );
                s.advance();
            }
            is_member_modifier(s, TokenKind::Mut) && s.eat(TokenKind::Mut)
        }
    };
    let is_async = s.check(TokenKind::Async)
        && !matches!(
            s.peek_kind(1),
            TokenKind::LParen | TokenKind::Colon | TokenKind::Question | TokenKind::LAngle
        )
        && s.eat(TokenKind::Async);

    if s.check(TokenKind::LBracket) {
        s.advance();
        super::super::params::parse_single_param(s)?;
        s.expect(TokenKind::RBracket)?;
        s.expect(TokenKind::Colon)?;
        let value_type = parse_type(s)?;
        s.eat(TokenKind::Semicolon);
        let full_range = s.span_from(mem_range);
        reject_mut_on_callable_member(s, mutable, mem_range);
        s.push_diagnostic(
            ErrorCode::ForbiddenIndexSignature,
            vn_core::ForeignForm::IndexSignature.message(),
            full_range,
        );
        return Ok(InterfaceMember::Property {
            key: s.interner.intern(TokenKind::Placeholder.as_str()),
            key_range: full_range,
            type_ann: value_type,
            optional: false,
            readonly: false,
            range: full_range,
        });
    }
    if s.check(TokenKind::LParen) {
        let params = super::super::params::parse_params(s)?;
        s.expect(TokenKind::Colon)?;
        let return_type = parse_type(s)?;
        s.eat(TokenKind::Semicolon);
        let full_range = s.span_from(mem_range);
        reject_mut_on_callable_member(s, mutable, mem_range);
        return Ok(InterfaceMember::Callable {
            params,
            return_type,
            range: full_range,
        });
    }

    let (key, key_range) = member_key_name(s)?;
    let optional = s.eat(TokenKind::Question);

    if s.check(TokenKind::LParen) || s.check(TokenKind::LAngle) {
        let type_params = if s.check(TokenKind::LAngle) {
            parse_type_params(s)?
        } else {
            vec![]
        };
        let params = super::super::params::parse_params(s)?;
        super::super::params::reject_defaults(s, &params, "an interface method");
        let return_type = if s.eat(TokenKind::Colon) {
            Some(parse_type(s)?)
        } else {
            None
        };
        s.eat_semicolon();
        let full_range = s.span_from(mem_range);
        reject_mut_on_callable_member(s, mutable, mem_range);
        return Ok(InterfaceMember::Method {
            key,
            key_range,
            type_params,
            params,
            return_type,
            optional,
            is_async,
            range: full_range,
        });
    }

    s.expect(TokenKind::Colon)?;
    let type_ann = parse_type(s)?;
    s.eat_semicolon();
    let full_range = s.span_from(mem_range);
    Ok(InterfaceMember::Property {
        key,
        key_range,
        type_ann,
        optional,
        readonly: match context {
            MemberContext::Record => false,
            MemberContext::Contract => !mutable,
        },
        range: full_range,
    })
}

pub fn parse_type_alias_decl(s: &mut TokenStream) -> PResult<Decl> {
    let range = s.range();
    s.expect(TokenKind::Type)?;
    let id_offset = s.range().start.offset;
    let id = s.expect_id()?;

    let type_params = if s.check(TokenKind::LAngle) {
        parse_type_params(s)?
    } else {
        vec![]
    };

    s.expect(TokenKind::Eq)?;

    let alias = if s.check(TokenKind::Unique) && s.peek_kind(1) != TokenKind::Semicolon {
        parse_unique_base(s, id, &type_params)?
    } else {
        parse_type(s)?
    };
    s.eat_semicolon();
    let full_range = s.span_from(range);
    Ok(Decl::TypeAlias(TypeAliasDecl {
        id,
        id_offset,
        ast_id: s.next_ast_id(),
        type_params,
        alias,
        range: full_range,
    }))
}

fn parse_unique_base(
    s: &mut TokenStream,
    id: Atom,
    type_params: &[TypeParam],
) -> PResult<TypeNode> {
    let range = s.range();
    s.advance();
    let name_range = s.range();
    let base = LangPrimitive::of(s.lexeme()).filter(|p| p.is_value());
    let node = parse_type(s)?;
    let bare = matches!(node.kind, TypeKind::Primitive(_) | TypeKind::Named(..));
    let Some(base) = base.filter(|_| bare && type_params.is_empty()) else {
        s.push_error(
            "`unique` makes a distinct type from a number, `str`, `char`, `bool`, `bigint` or `decimal`, without type parameters"
                .to_string(),
            s.span_from(range),
        );
        return Ok(node);
    };
    Ok(s.type_node(
        s.span_from(range),
        TypeKind::Unique(QualifiedName::single(id, name_range), (), base),
    ))
}

pub fn parse_namespace_decl(s: &mut TokenStream, is_declare: bool) -> PResult<NamespaceDecl> {
    let range = s.range();
    s.advance();
    let id_offset = s.range().start.offset;
    let id = s.expect_id()?;
    s.expect(TokenKind::LBrace)?;
    let mut body = vec![];
    while !s.check(TokenKind::RBrace) && !s.is_eof() {
        while s.eat(TokenKind::Semicolon) {}
        if s.check(TokenKind::RBrace) {
            break;
        }
        let stmt = super::super::stmts::parse_stmt_or_decl_inner(s)?;
        let node = s.arena.stmt(stmt);
        let stmt_range = node.range;
        if let StmtKind::Decl(d) = node.kind.clone() {
            body.push(*d);
        } else {
            s.push_error(
                "a namespace holds declarations only: move this statement into a function"
                    .to_owned(),
                stmt_range,
            );
        }
    }
    s.expect(TokenKind::RBrace)?;
    let full_range = s.span_from(range);
    Ok(NamespaceDecl {
        id,
        id_offset,
        ast_id: s.next_ast_id(),
        body,
        is_declare,
        range: full_range,
    })
}

fn reject_mut_on_callable_member(
    s: &mut TokenStream,
    mutable: bool,
    range: vn_core::source::SourceRange,
) {
    if mutable {
        s.push_error(
            "`mut` applies to properties, not to methods".to_owned(),
            range,
        );
    }
}
