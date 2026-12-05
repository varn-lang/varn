use std::sync::Arc;

use rustc_hash::FxHashMap;
use vn_core::TokenKind;

use super::{MOD_DECLARATION, TT_NUMBER, TT_STRING};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colored {
    pub line: u32,
    pub col: u32,
    pub len: u32,
    pub at: u32,
    pub bytes: u32,
    pub kind: u32,
    pub modifiers: u32,
}

pub struct Painted {
    pub source: Arc<str>,
    pub tokens: Vec<Colored>,
}

struct Changed {
    first: usize,
    old_end: usize,
    new_end: usize,
}

impl Changed {
    fn between(old: &[&str], new: &[&str]) -> Self {
        let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let kept = old[first..]
            .iter()
            .rev()
            .zip(new[first..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        Self {
            first,
            old_end: old.len() - kept,
            new_end: new.len() - kept,
        }
    }
}

pub fn carry(previous: &Painted, source: &Arc<str>) -> Painted {
    let old: Vec<&str> = previous.source.split_inclusive('\n').collect();
    let new: Vec<&str> = source.split_inclusive('\n').collect();
    let changed = Changed::between(&old, &new);

    let head = previous
        .tokens
        .partition_point(|t| (t.line as usize) < changed.first);
    let tail = previous
        .tokens
        .partition_point(|t| (t.line as usize) < changed.old_end);
    let mut tokens = Vec::with_capacity(previous.tokens.len() + 16);
    tokens.extend_from_slice(&previous.tokens[..head]);
    repaint(previous, &old, &new, &changed, head..tail, &mut tokens);
    tokens.extend(previous.tokens[tail..].iter().map(|t| Colored {
        line: (t.line as usize - changed.old_end + changed.new_end) as u32,
        ..*t
    }));

    Painted {
        source: Arc::clone(source),
        tokens,
    }
}

fn word_of<'a>(lines: &[&'a str], token: &Colored) -> Option<&'a str> {
    lines
        .get(token.line as usize)?
        .get(token.at as usize..(token.at + token.bytes) as usize)
}

fn repaint(
    previous: &Painted,
    old: &[&str],
    new: &[&str],
    changed: &Changed,
    replaced: std::ops::Range<usize>,
    out: &mut Vec<Colored>,
) {
    let region = new[changed.first..changed.new_end].concat();
    if region.is_empty() {
        return;
    }
    let (lexed, _, _, _) = vn_lexer::scan(&region, "");
    let lexed: Vec<(usize, usize, usize, TokenKind)> = lexed
        .iter()
        .filter_map(|t| {
            let start = t.range.start.offset as usize;
            let end = t.range.end.offset as usize;
            let line_start = region.get(..start)?.rfind('\n').map_or(0, |i| i + 1);
            let line = (t.range.start.line as usize).checked_sub(1)?;
            (end > start).then_some((line, start - line_start, end - start, t.kind))
        })
        .collect();

    let word =
        |line: usize, at: usize, bytes: usize| new.get(changed.first + line)?.get(at..at + bytes);
    let mut known: FxHashMap<&str, Option<(u32, u32)>> = lexed
        .iter()
        .filter_map(|&(line, at, bytes, _)| Some((word(line, at, bytes)?, None)))
        .collect();
    for (index, token) in previous.tokens.iter().enumerate() {
        let Some(slot) = word_of(old, token).and_then(|w| known.get_mut(w)) else {
            continue;
        };
        if replaced.contains(&index) {
            *slot = Some((token.kind, token.modifiers));
        } else if slot.is_none() {
            *slot = Some((token.kind, token.modifiers & !MOD_DECLARATION));
        }
    }

    for (line, at, bytes, kind) in lexed {
        let Some(text) = word(line, at, bytes) else {
            continue;
        };
        let Some((tt, modifiers)) = known
            .get(text)
            .copied()
            .flatten()
            .or_else(|| literal_color(kind).map(|tt| (tt, 0)))
        else {
            continue;
        };
        let line = changed.first + line;
        let units = |s: &str| s.encode_utf16().count() as u32;
        out.push(Colored {
            line: line as u32,
            col: units(&new[line][..at]),
            len: units(text),
            at: at as u32,
            bytes: bytes as u32,
            kind: tt,
            modifiers,
        });
    }
}

fn literal_color(kind: TokenKind) -> Option<u32> {
    if !kind.is_literal() {
        None
    } else if matches!(kind, TokenKind::Str | TokenKind::Char) {
        Some(TT_STRING)
    } else {
        Some(TT_NUMBER)
    }
}
