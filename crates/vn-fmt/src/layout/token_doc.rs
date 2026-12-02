use crate::doc::Doc;
use crate::spacing::{Context, Gap};
use crate::tokens::Comment;

pub(super) fn comment_doc(comment: &Comment) -> Doc {
    if !comment.text.contains('\n') {
        return Doc::text(comment.text.clone());
    }
    let mut parts = Vec::new();
    for (index, line) in comment.text.split('\n').enumerate() {
        let trimmed = line.trim();
        if index > 0 {
            parts.push(Doc::Hard);
            if trimmed.starts_with('*') {
                parts.push(Doc::Space);
            }
        }
        parts.push(Doc::text(trimmed.to_string()));
    }
    Doc::Concat(parts)
}

impl<'a> super::Layout<'a> {
    pub(super) fn leading(&self, index: usize) -> Doc {
        let mut parts = Vec::new();
        for (position, comment) in self.stream.toks[index].leading.iter().enumerate() {
            if position > 0 && comment.blank_before {
                parts.push(Doc::Hard);
            }
            parts.push(comment_doc(comment));
            parts.push(if comment.line || comment.newline_after {
                Doc::Hard
            } else {
                Doc::Space
            });
        }
        Doc::Concat(parts)
    }

    pub(super) fn trailing(&self, index: usize) -> Doc {
        let mut parts = Vec::new();
        for comment in &self.stream.toks[index].trailing {
            parts.push(Doc::Suffix(format!(" {}", comment.text)));
            if comment.line {
                parts.push(Doc::BreakParent);
            }
        }
        Doc::Concat(parts)
    }

    pub(super) fn core(&self, index: usize) -> Doc {
        let tok = &self.stream.toks[index];
        if tok.text.contains('\n') {
            Doc::Raw(tok.text.clone())
        } else {
            Doc::text(tok.text.clone())
        }
    }

    pub(super) fn token(&self, index: usize) -> Doc {
        Doc::Concat(vec![
            self.leading(index),
            self.core(index),
            self.trailing(index),
        ])
    }

    pub(super) fn separation(&self, next: usize) -> Doc {
        let toks = &self.stream.toks;
        let previous = next - 1;
        if self.facts.decorator_ends.contains(&previous) {
            return if toks[next].newline_before {
                Doc::Hard
            } else {
                Doc::Space
            };
        }
        let had_space = toks[next].start > toks[previous].end;
        let context = Context {
            toks,
            ternary: &self.facts.ternary,
            comparisons: &self.facts.comparisons,
        };
        match context.gap(next, had_space) {
            Gap::None => Doc::Nil,
            Gap::Space => Doc::Space,
        }
    }
}
