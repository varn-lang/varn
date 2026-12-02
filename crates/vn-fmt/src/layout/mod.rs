mod chain_doc;
mod groups;
mod token_doc;

use self::token_doc::comment_doc;
use crate::chains::Chain;
use crate::doc::Doc;
use crate::facts::Facts;
use crate::tokens::{is_open, TokenStream};
use std::collections::BTreeSet;
use vn_core::TokenKind as K;

pub struct Layout<'a> {
    pub stream: &'a TokenStream,
    pub facts: &'a Facts,
    template_depth: usize,
}

impl<'a> Layout<'a> {
    pub fn new(stream: &'a TokenStream, facts: &'a Facts) -> Self {
        Self {
            stream,
            facts,
            template_depth: 0,
        }
    }

    pub(super) fn flat(&self) -> bool {
        self.template_depth > 0
    }

    pub(super) fn sequence(&mut self, lo: usize, hi: usize) -> Doc {
        let toks = &self.stream.toks;
        let mut parts = Vec::new();
        let mut index = lo;
        let mut first = true;
        while index < hi {
            let kind = toks[index].kind;
            let close = self.stream.close_of[index].filter(|close| *close < hi);
            let chain = self
                .facts
                .chains
                .get(&index)
                .and_then(|list| list.iter().find(|chain| chain.end < hi))
                .cloned();
            let assign = self
                .facts
                .assigns
                .get(&index)
                .copied()
                .filter(|end| *end < hi);
            let (doc, last) = match (is_open(kind), close) {
                _ if chain.is_some() && !self.flat() => {
                    let chain = chain.expect("checked");
                    (self.chain(index, &chain), chain.end)
                }
                _ if assign.is_some() && !self.flat() => {
                    let end = assign.expect("checked");
                    let rhs = self.sequence(index + 1, end + 1);
                    (
                        Doc::Concat(vec![
                            self.token(index),
                            Doc::group(Doc::indent(Doc::Concat(vec![Doc::Line, rhs]))),
                        ]),
                        end,
                    )
                }
                (true, Some(close)) => {
                    let doc = if kind == K::LBrace && self.facts.containers.contains_key(&index) {
                        self.vertical(index, close)
                    } else {
                        self.group(index, close)
                    };
                    (doc, close)
                }
                _ => {
                    if kind == K::TemplateHead {
                        self.template_depth += 1;
                    } else if kind == K::TemplateTail {
                        self.template_depth = self.template_depth.saturating_sub(1);
                    }
                    (self.token(index), index)
                }
            };
            if !first {
                parts.push(self.separation(index));
            }
            first = false;
            parts.push(doc);
            index = last + 1;
        }
        Doc::Concat(parts)
    }

    pub(super) fn sequence_skipping(
        &mut self,
        lo: usize,
        hi: usize,
        _chain_start: usize,
        _chain_end: usize,
    ) -> Doc {
        self.sequence(lo, hi)
    }

    pub fn root(&mut self) -> Doc {
        let toks = &self.stream.toks;
        let end = toks.len() - 1;
        let mut starts: BTreeSet<usize> = BTreeSet::new();
        for offset in &self.facts.root_items {
            let index = self.stream.index_at_or_after(*offset);
            if index < end {
                starts.insert(index);
            }
        }
        if end > 0 {
            starts.insert(0);
        }
        let starts: Vec<usize> = starts.into_iter().collect();
        let mut parts = vec![self.separated(&starts, end)];
        for comment in &self.stream.toks[end].leading {
            if !starts.is_empty() {
                parts.push(Doc::Hard);
            }
            if comment.blank_before && !starts.is_empty() {
                parts.push(Doc::Hard);
            }
            parts.push(comment_doc(comment));
        }
        if !starts.is_empty() || !self.stream.toks[end].leading.is_empty() {
            parts.push(Doc::Hard);
        }
        Doc::Concat(parts)
    }
}
