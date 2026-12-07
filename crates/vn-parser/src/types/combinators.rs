use super::TypeContext;
use crate::error::{PResult, ParseError};
use crate::stream::TokenStream;
use vn_core::ast::TypeNode;
use vn_core::{TokenKind, TypeKind};

pub(crate) fn parse_union_type(s: &mut TokenStream, ctx: TypeContext) -> PResult<TypeNode> {
    let start = s.range();
    let first = parse_member_type(s, ctx)?;

    if !s.check(TokenKind::Pipe) {
        return Ok(first);
    }

    let mut members = vec![first];
    while s.eat(TokenKind::Pipe) {
        members.push(parse_member_type(s, ctx)?);
    }
    let full_range = s.span_from(start);
    Ok(s.type_node(full_range, TypeKind::Union(members)))
}

fn parse_member_type(s: &mut TokenStream, ctx: TypeContext) -> PResult<TypeNode> {
    let member = super::suffixes::parse_array_type(s, ctx)?;
    if s.check(TokenKind::Amp) {
        return Err(ParseError::invalid(
            vn_core::ForeignForm::IntersectionType.message(),
        ));
    }
    Ok(member)
}
