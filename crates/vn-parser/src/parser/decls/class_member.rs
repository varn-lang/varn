use super::class_key::member_key_name;
use crate::error::{PResult, ParseError};
use crate::expressions::parse_expr;
use crate::stream::TokenStream;
use crate::types::{parse_type, parse_type_params};
use vn_core::ast::{ClassMember, Modifiers};
use vn_core::TokenKind;

pub fn parse_class_member(
    s: &mut TokenStream,
    class_is_declare: bool,
    range: vn_core::SourceRange,
) -> PResult<ClassMember> {
    let decorators = super::super::patterns::parse_decorator_list(s)?;

    let mods = super::class_mods::parse_member_mods(s);

    if mods.is_static && s.check(TokenKind::LBrace) {
        return Err(ParseError::invalid(
            vn_core::ForeignForm::StaticBlock.message(),
        ));
    }

    if s.kind() == TokenKind::Identifier
        && vn_core::ForeignForm::of_word(s.lexeme()) == Some(vn_core::ForeignForm::Destructor)
        && matches!(s.peek_kind(1), TokenKind::LBrace | TokenKind::LParen)
    {
        return Err(ParseError::invalid(
            vn_core::ForeignForm::Destructor.message(),
        ));
    }

    let stray = matches!(
        s.peek_kind(0),
        TokenKind::Let | TokenKind::Const | TokenKind::Var | TokenKind::Function
    ) && s.peek_kind(1) == TokenKind::Identifier;
    if stray {
        s.push_diagnostic(
            vn_core::ErrorCode::InvalidStatement,
            "a class member takes no 'let', 'const', 'var' or 'function': write 'name: Type' or 'name(...) { ... }'"
                .to_owned(),
            s.range(),
        );
        s.advance();
    }

    if s.check(TokenKind::Constructor) {
        if mods.is_static
            || mods.is_abstract
            || mods.is_override
            || mods.is_readonly
            || mods.is_async
            || mods.is_generator
        {
            s.push_diagnostic(
                vn_core::ErrorCode::InvalidStatement,
                "a constructor takes only a visibility: `static`, `abstract`, `override`, `readonly`, `async` and `*` do not apply to it".to_owned(),
                s.range(),
            );
        }
        s.advance();
        let params = super::super::params::parse_params(s)?;
        let body = if class_is_declare {
            if s.check(TokenKind::LBrace) {
                return Err(ParseError::invalid(
                    "declare constructor cannot have a body".to_owned(),
                ));
            }
            s.eat_semicolon();
            s.stmt(s.range(), vn_core::ast::StmtKind::Empty)
        } else {
            super::super::stmts::parse_block(s)?
        };
        let full_range = s.span_from(range);
        return Ok(ClassMember::Constructor {
            visibility: mods.visibility,
            params,
            body,
            decorators,
            range: full_range,
        });
    }

    let is_get = s.check(TokenKind::Get) && {
        let nk = s.peek_kind(1);
        nk != TokenKind::LParen
            && nk != TokenKind::LAngle
            && nk != TokenKind::Semicolon
            && nk != TokenKind::Colon
    };
    let is_set = s.check(TokenKind::Set) && {
        let nk = s.peek_kind(1);
        nk != TokenKind::LParen
            && nk != TokenKind::LAngle
            && nk != TokenKind::Semicolon
            && nk != TokenKind::Colon
    };

    if is_get {
        s.advance();
        let (key, key_range) = member_key_name(s)?;
        s.expect(TokenKind::LParen)?;
        s.expect(TokenKind::RParen)?;
        let return_type = if s.eat(TokenKind::Colon) {
            Some(parse_type(s)?)
        } else {
            None
        };
        let body = if s.check(TokenKind::LBrace) {
            if class_is_declare {
                return Err(ParseError::invalid(
                    "declare getter cannot have a body".to_owned(),
                ));
            }
            Some(s.in_function_body(mods.is_async, super::super::stmts::parse_block)?)
        } else {
            s.eat_semicolon();
            require_bodyless(s, &mods, class_is_declare, range);
            None
        };
        let full_range = s.span_from(range);
        return Ok(ClassMember::Getter {
            key,
            key_range,
            return_type,
            body,
            modifiers: mods,
            decorators,
            range: full_range,
        });
    }
    if is_set {
        s.advance();
        let (key, key_range) = member_key_name(s)?;
        s.expect(TokenKind::LParen)?;
        let param = super::super::params::parse_single_param(s)?;
        s.expect(TokenKind::RParen)?;
        super::super::params::reject_defaults(s, std::slice::from_ref(&param), "a setter");
        let body = if s.check(TokenKind::LBrace) {
            if class_is_declare {
                return Err(ParseError::invalid(
                    "declare setter cannot have a body".to_owned(),
                ));
            }
            Some(super::super::stmts::parse_block(s)?)
        } else {
            s.eat_semicolon();
            require_bodyless(s, &mods, class_is_declare, range);
            None
        };
        let full_range = s.span_from(range);
        return Ok(ClassMember::Setter {
            key,
            key_range,
            param,
            body,
            modifiers: mods,
            decorators,
            range: full_range,
        });
    }

    let (key, key_range) = member_key_name(s)?;
    let type_params = if s.check(TokenKind::LAngle) {
        parse_type_params(s)?
    } else {
        vec![]
    };

    if s.check(TokenKind::LParen) {
        let params = super::super::params::parse_params(s)?;
        let return_type = if s.eat(TokenKind::Colon) {
            Some(parse_type(s)?)
        } else {
            None
        };
        let body = if s.check(TokenKind::LBrace) {
            if class_is_declare {
                return Err(ParseError::invalid(
                    "declare method cannot have a body".to_owned(),
                ));
            }
            Some(super::super::stmts::parse_block(s)?)
        } else {
            s.eat_semicolon();
            require_bodyless(s, &mods, class_is_declare, range);
            if mods.is_abstract || mods.is_declare || class_is_declare {
                super::super::params::reject_defaults(s, &params, "a method without a body");
            }
            None
        };
        let full_range = s.span_from(range);
        return Ok(ClassMember::Method {
            key,
            key_range,
            type_params,
            params,
            return_type,
            body,
            modifiers: mods,
            decorators,
            range: full_range,
        });
    }

    let type_ann = if s.eat(TokenKind::Colon) {
        Some(parse_type(s)?)
    } else {
        None
    };
    let init = if s.eat(TokenKind::Eq) {
        if class_is_declare {
            return Err(ParseError::invalid(
                "declare property cannot have initializer".to_owned(),
            ));
        }
        Some(parse_expr(s)?)
    } else {
        None
    };
    s.eat_semicolon();
    let full_range = s.span_from(range);
    Ok(ClassMember::Property {
        key,
        key_range,
        type_ann,
        init,
        modifiers: mods,
        decorators,
        range: full_range,
    })
}

fn require_bodyless(
    s: &mut TokenStream,
    mods: &Modifiers,
    class_is_declare: bool,
    range: vn_core::SourceRange,
) {
    if !(mods.is_abstract || mods.is_declare || class_is_declare) {
        s.push_error(
            "a member needs a body unless it is `abstract`".to_owned(),
            range,
        );
    }
}
