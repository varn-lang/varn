use crate::chains::{Chain, ChainKind};
use crate::doc::Doc;
use vn_core::TokenKind as K;

impl<'a> super::Layout<'a> {
    pub(super) fn chain(&mut self, start: usize, chain: &Chain) -> Doc {
        let toks = &self.stream.toks;
        let end = chain.end;
        match &chain.kind {
            ChainKind::Operators(operators) | ChainKind::Pipeline(operators) => {
                let leading_operator = matches!(chain.kind, ChainKind::Pipeline(_));
                let mut bounds = vec![start];
                for op in operators {
                    bounds.push(*op);
                }
                let mut tail = Vec::new();
                let first = self.sequence_skipping(start, operators[0], start, end);
                for (position, op) in operators.iter().enumerate() {
                    let stop = operators.get(position + 1).copied().unwrap_or(end + 1);
                    let operand = self.sequence_skipping(op + 1, stop, start, end);
                    let operator = self.token(*op);
                    if leading_operator {
                        tail.extend([Doc::Line, operator, Doc::Space, operand]);
                    } else {
                        tail.extend([Doc::Space, operator, Doc::Line, operand]);
                    }
                }
                let _ = toks;
                Doc::group(Doc::Concat(vec![first, Doc::indent(Doc::Concat(tail))]))
            }
            ChainKind::Members(dots) => {
                let head_end = dots[0];
                let short_head = head_end == start + 1
                    && matches!(toks[start].kind, K::This | K::Identifier)
                    && toks[start].text.chars().count() <= crate::INDENT_WIDTH;
                let first_link = usize::from(short_head);
                let head = self.sequence(start, dots.get(first_link).copied().unwrap_or(end + 1));
                let mut links = Vec::new();
                for (position, dot) in dots.iter().enumerate().skip(first_link) {
                    let stop = dots.get(position + 1).copied().unwrap_or(end + 1);
                    links.push(self.sequence(*dot, stop));
                }
                let spill = head.forces_break()
                    || links[..links.len().saturating_sub(1)]
                        .iter()
                        .any(Doc::forces_break);
                let mut tail = Vec::new();
                for link in links {
                    tail.extend([Doc::Soft, link]);
                }
                Doc::Group(
                    Box::new(Doc::Concat(vec![head, Doc::indent(Doc::Concat(tail))])),
                    spill,
                )
            }
            ChainKind::Ternary {
                question,
                colon,
                trailing_question,
            } => {
                let test = self.sequence(start, *question);
                let consequent = self.sequence(question + 1, *colon);
                let alternate = self.sequence(colon + 1, end + 1);
                let question_token = self.token(*question);
                let colon_token = self.token(*colon);
                let tail = if *trailing_question {
                    vec![
                        Doc::Space,
                        question_token,
                        Doc::Space,
                        consequent,
                        Doc::Space,
                        colon_token,
                        Doc::Line,
                        alternate,
                    ]
                } else {
                    vec![
                        Doc::Line,
                        question_token,
                        Doc::Space,
                        consequent,
                        Doc::Line,
                        colon_token,
                        Doc::Space,
                        alternate,
                    ]
                };
                Doc::group(Doc::Concat(vec![test, Doc::indent(Doc::Concat(tail))]))
            }
        }
    }
}
