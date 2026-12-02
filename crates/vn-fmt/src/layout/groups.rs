use super::token_doc::comment_doc;
use crate::doc::Doc;
use crate::spacing::ends_operand;
use crate::tokens::is_open;
use std::collections::BTreeSet;
use vn_core::TokenKind as K;

impl<'a> super::Layout<'a> {
    pub(super) fn items(&self, container: usize, close: usize) -> Vec<usize> {
        let mut starts: BTreeSet<usize> = BTreeSet::new();
        for offset in &self.facts.containers[&container] {
            let index = self.stream.index_at_or_after(*offset);
            if index > container && index < close {
                starts.insert(index);
            }
        }
        if close > container + 1 {
            starts.insert(container + 1);
        }
        starts.into_iter().collect()
    }

    pub(super) fn separated(&mut self, starts: &[usize], end: usize) -> Doc {
        let mut parts = Vec::new();
        for (position, start) in starts.iter().enumerate() {
            let stop = starts.get(position + 1).copied().unwrap_or(end);
            if position > 0 {
                parts.push(Doc::Hard);
                if self.stream.toks[*start].blank_before {
                    parts.push(Doc::Hard);
                }
            }
            parts.push(self.sequence(*start, stop));
        }
        Doc::Concat(parts)
    }

    pub(super) fn dangling(&self, close: usize) -> Vec<Doc> {
        let mut parts = Vec::new();
        for comment in &self.stream.toks[close].leading {
            parts.push(Doc::Hard);
            if comment.blank_before {
                parts.push(Doc::Hard);
            }
            parts.push(comment_doc(comment));
        }
        parts
    }

    pub(super) fn vertical(&mut self, open: usize, close: usize) -> Doc {
        let starts = self.items(open, close);
        let open_doc = self.token(open);
        let close_core = Doc::Concat(vec![self.core(close), self.trailing(close)]);
        let dangling = self.dangling(close);
        if starts.is_empty() && dangling.is_empty() {
            return Doc::Concat(vec![open_doc, close_core]);
        }
        let mut inner = vec![Doc::Hard, self.separated(&starts, close)];
        if starts.is_empty() {
            inner.clear();
            inner.extend(dangling);
        } else {
            inner.extend(dangling);
        }
        Doc::Concat(vec![
            open_doc,
            Doc::indent(Doc::Concat(inner)),
            Doc::Hard,
            close_core,
        ])
    }

    pub(super) fn group(&mut self, open: usize, close: usize) -> Doc {
        let toks = &self.stream.toks;
        let kind = toks[open].kind;
        let flat = self.flat();
        let open_doc = self.token(open);
        let close_core = Doc::Concat(vec![self.core(close), self.trailing(close)]);
        let dangling = self.dangling(close);
        if close == open + 1 && dangling.is_empty() {
            return Doc::Concat(vec![open_doc, close_core]);
        }

        let indexing = matches!(kind, K::LBracket | K::QuestionLBracket)
            && open > 0
            && ends_operand(&toks[open - 1], open.checked_sub(2).map(|b| &toks[b]));
        if indexing {
            let inside = self.sequence(open + 1, close);
            return Doc::Concat(vec![open_doc, inside, Doc::Concat(dangling), close_core]);
        }

        let for_header = open > 0 && toks[open - 1].kind == K::For;
        let semicolons = kind == K::LBrace || for_header;
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut separators: Vec<usize> = Vec::new();
        let mut cursor = open + 1;
        let mut scan = open + 1;
        while scan < close {
            let scanned = toks[scan].kind;
            if is_open(scanned) {
                scan = self.stream.close_of[scan].unwrap_or(scan) + 1;
                continue;
            }
            if scanned == K::Comma || (scanned == K::Semicolon && semicolons) {
                ranges.push((cursor, scan));
                separators.push(scan);
                cursor = scan + 1;
            }
            scan += 1;
        }
        let trailing_separator = if cursor >= close {
            separators.pop()
        } else {
            ranges.push((cursor, close));
            None
        };

        let mut docs: Vec<Doc> = ranges
            .iter()
            .map(|(lo, hi)| self.sequence(*lo, *hi))
            .collect();
        let has_separator = !separators.is_empty() || trailing_separator.is_some();
        let call_like = kind == K::LParen
            && open > 0
            && ends_operand(&toks[open - 1], open.checked_sub(2).map(|b| &toks[b]));
        let trailing_allowed = !flat
            && !for_header
            && (matches!(kind, K::LBracket | K::QuestionLBracket | K::LBrace)
                || (kind == K::LParen
                    && (has_separator || call_like)
                    && !ranges
                        .last()
                        .is_some_and(|(lo, _)| toks[*lo].kind == K::DotDotDot)));
        let separator_text = separators
            .last()
            .copied()
            .or(trailing_separator)
            .map(|index| toks[index].text.clone())
            .unwrap_or_else(|| ",".to_string());

        let sole_literal = ranges.len() == 1 && {
            let (lo, hi) = ranges[0];
            let head = if toks[lo].kind == K::Hash { lo + 1 } else { lo };
            hi > head
                && matches!(toks[head].kind, K::LBracket | K::LBrace)
                && self.stream.close_of[head] == Some(hi - 1)
        };
        let hug = kind == K::LParen
            && !flat
            && !docs.is_empty()
            && (sole_literal
                || (docs.last().is_some_and(Doc::forces_break)
                    && docs[..docs.len() - 1].iter().all(|doc| !doc.forces_break())));
        if hug {
            let mut parts = vec![open_doc];
            let count = docs.len();
            for (position, doc) in docs.drain(..).enumerate() {
                parts.push(doc);
                if position + 1 < count {
                    parts.push(self.token(separators[position]));
                    parts.push(Doc::Space);
                }
            }
            if let (Some(index), false) = (trailing_separator, trailing_allowed) {
                parts.push(self.token(index));
            }
            parts.push(close_core);
            return Doc::group(Doc::Concat(parts));
        }

        let arrow_head = if kind == K::LParen && !flat && !docs.is_empty() {
            self.arrow_tail(ranges[ranges.len() - 1])
        } else {
            None
        };
        let hugged = arrow_head.and_then(|head_end| {
            let (last_lo, _) = ranges[ranges.len() - 1];
            if docs[..docs.len() - 1].iter().any(Doc::forces_break) || !dangling.is_empty() {
                return None;
            }
            let mut head_parts = vec![open_doc.clone()];
            let mut parts = vec![open_doc.clone()];
            for (position, doc) in docs.iter().enumerate() {
                parts.push(doc.clone());
                if position + 1 < docs.len() {
                    let separator = self.token(separators[position]);
                    head_parts.extend([doc.clone(), separator.clone(), Doc::Space]);
                    parts.extend([separator, Doc::Space]);
                }
            }
            head_parts.push(self.sequence(last_lo, head_end + 1));
            if let (Some(index), false) = (trailing_separator, trailing_allowed) {
                parts.push(self.token(index));
            }
            parts.push(close_core.clone());
            Some((Doc::Concat(head_parts), Doc::group(Doc::Concat(parts))))
        });

        let spaced = kind == K::LBrace;
        let soft = if flat {
            if spaced {
                Doc::Space
            } else {
                Doc::Nil
            }
        } else if spaced {
            Doc::Line
        } else {
            Doc::Soft
        };
        let line = if flat { Doc::Space } else { Doc::Line };

        let mut inner = vec![soft.clone()];
        let count = docs.len();
        for (position, doc) in docs.into_iter().enumerate() {
            inner.push(doc);
            if position + 1 < count {
                inner.push(self.token(separators[position]));
                inner.push(line.clone());
            }
        }
        if let Some(index) = trailing_separator {
            inner.push(self.trailing(index));
        }
        if trailing_allowed {
            inner.push(Doc::if_break(Doc::text(separator_text), Doc::Nil));
        } else if let Some(index) = trailing_separator {
            inner.push(self.core(index));
        }
        inner.extend(dangling);

        let mut forced = false;
        if kind == K::LBrace && !flat {
            let first = &toks[open + 1];
            forced = open + 1 != close && first.newline_before;
        }
        let mut parts = vec![open_doc, Doc::indent(Doc::Concat(inner)), soft, close_core];
        if forced {
            parts.insert(0, Doc::BreakParent);
        }
        let expanded = Doc::group(Doc::Concat(parts));
        match hugged {
            Some((head, hugged)) => Doc::hugging(head, hugged, expanded),
            None => expanded,
        }
    }

    pub(super) fn arrow_tail(&self, range: (usize, usize)) -> Option<usize> {
        let toks = &self.stream.toks;
        let (lo, hi) = range;
        let mut index = lo;
        while index < hi {
            if toks[index].kind == K::FatArrow {
                return self
                    .facts
                    .assigns
                    .get(&index)
                    .filter(|end| **end + 1 == hi)
                    .map(|_| index);
            }
            index = match self.stream.close_of[index] {
                Some(close) if is_open(toks[index].kind) => close + 1,
                _ => index + 1,
            };
        }
        None
    }
}
