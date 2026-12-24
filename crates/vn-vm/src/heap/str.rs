use crate::error::StackTrace;
use std::rc::Rc;
use std::sync::Arc;
use vn_types::RuntimeString;

pub(crate) mod ascii_flag {
    pub const UNKNOWN: u8 = 0;
    pub const YES: u8 = 1;
    pub const NO: u8 = 2;
    pub const INTERNED_BIT: u8 = 0x80;

    #[inline]
    pub const fn known(ascii: bool) -> u8 {
        if ascii {
            YES
        } else {
            NO
        }
    }
}

pub const INLINE_STR_CAP: usize = 37;

#[derive(Clone)]
pub enum HeapStr {
    Shared(RuntimeString, std::cell::Cell<u8>),
    Ext {
        buf: Rc<std::cell::UnsafeCell<String>>,
        len: usize,
        ascii: std::cell::Cell<u8>,
    },

    Inline {
        len: u8,
        ascii: std::cell::Cell<u8>,
        bytes: [u8; INLINE_STR_CAP],
    },

    View {
        base: RuntimeString,
        start: usize,
        len: usize,
        ascii: std::cell::Cell<u8>,
    },

    Trace {
        calls: Arc<StackTrace>,
        text: std::cell::OnceCell<RuntimeString>,
        ascii: std::cell::Cell<u8>,
    },
}

impl HeapStr {
    #[inline]
    pub(crate) fn shared(s: RuntimeString) -> Self {
        let flag = if s.is_ascii() {
            ascii_flag::YES
        } else {
            ascii_flag::NO
        };
        HeapStr::Shared(s, std::cell::Cell::new(flag))
    }

    /// Full-length views over an append-only buffer. The buffer only grows
    /// (`reserve`/`push_str`); every view length stays a valid prefix, so all
    /// borrows derived here are transient and no writer overlaps a live one.
    /// Only `Shared` strings enter the interner; an `Ext` tip is never interned.
    #[inline]
    pub(crate) fn ext(buf: Rc<std::cell::UnsafeCell<String>>, len: usize, ascii: u8) -> Self {
        HeapStr::Ext {
            buf,
            len,
            ascii: std::cell::Cell::new(ascii),
        }
    }

    /// Bytes are copied from a valid `&str` at construction and never mutated
    /// afterwards; the unchecked read below stays in-bounds UTF-8 by construction.
    #[inline]
    pub(crate) fn inline(s: &str) -> Self {
        debug_assert!(s.len() <= INLINE_STR_CAP);
        let mut bytes = [0u8; INLINE_STR_CAP];
        bytes[..s.len()].copy_from_slice(s.as_bytes());
        let flag = if s.is_ascii() {
            ascii_flag::YES
        } else {
            ascii_flag::NO
        };
        HeapStr::Inline {
            len: s.len() as u8,
            ascii: std::cell::Cell::new(flag),
            bytes,
        }
    }

    #[inline]
    pub(crate) fn inline_room(len: usize, ascii: bool) -> Self {
        HeapStr::Inline {
            len: len as u8,
            ascii: std::cell::Cell::new(ascii_flag::known(ascii)),
            bytes: [0u8; INLINE_STR_CAP],
        }
    }

    #[inline]
    pub(crate) fn view(base: RuntimeString, start: usize, len: usize, ascii_known: bool) -> Self {
        debug_assert!(start <= base.len());
        debug_assert!(len <= base.len() - start);
        debug_assert!(base.is_char_boundary(start));
        debug_assert!(base.is_char_boundary(start + len));
        HeapStr::View {
            base,
            start,
            len,
            ascii: std::cell::Cell::new(if ascii_known {
                ascii_flag::YES
            } else {
                ascii_flag::UNKNOWN
            }),
        }
    }

    pub(crate) fn trace(calls: Arc<StackTrace>) -> Self {
        HeapStr::Trace {
            calls,
            text: std::cell::OnceCell::new(),
            ascii: std::cell::Cell::new(ascii_flag::UNKNOWN),
        }
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        match self {
            HeapStr::Trace { calls, text, .. } => text.get_or_init(|| Arc::from(calls.describe())),

            HeapStr::Shared(s, _) => s,

            HeapStr::Ext { buf, len, .. } => unsafe { &(&*buf.get())[..*len] },

            HeapStr::Inline { len, bytes, .. } => unsafe {
                std::str::from_utf8_unchecked(&bytes[..*len as usize])
            },

            HeapStr::View {
                base, start, len, ..
            } => &base[*start..*start + *len],
        }
    }

    #[inline]
    pub(crate) fn ascii_state(&self) -> u8 {
        match self {
            HeapStr::Shared(_, ascii) => ascii.get() & !ascii_flag::INTERNED_BIT,
            HeapStr::Ext { ascii, .. } => ascii.get() & !ascii_flag::INTERNED_BIT,
            HeapStr::Inline { ascii, .. } => ascii.get() & !ascii_flag::INTERNED_BIT,
            HeapStr::View { ascii, .. } | HeapStr::Trace { ascii, .. } => {
                ascii.get() & !ascii_flag::INTERNED_BIT
            }
        }
    }

    #[inline]
    pub(crate) fn is_ascii(&self) -> bool {
        match self.ascii_state() {
            ascii_flag::YES => true,
            ascii_flag::NO => false,
            _ => {
                let is = self.as_str().is_ascii();
                self.set_ascii_state(if is { ascii_flag::YES } else { ascii_flag::NO });
                is
            }
        }
    }

    #[inline]
    pub(crate) fn byte_len(&self) -> usize {
        match self {
            HeapStr::Shared(s, _) => s.len(),
            HeapStr::Ext { len, .. } => *len,
            HeapStr::Inline { len, .. } => *len as usize,
            HeapStr::View { len, .. } => *len,
            HeapStr::Trace { .. } => self.as_str().len(),
        }
    }

    #[inline]
    pub(crate) fn char_len(&self) -> usize {
        if self.is_ascii() {
            self.byte_len()
        } else {
            self.as_str().chars().count()
        }
    }

    #[inline]
    pub(crate) fn to_shared(&self) -> RuntimeString {
        match self {
            HeapStr::Shared(s, _) => Arc::clone(s),
            HeapStr::Trace { calls, text, .. } => {
                Arc::clone(text.get_or_init(|| Arc::from(calls.describe())))
            }
            HeapStr::Ext { buf, len, .. } => {
                let slice = unsafe { &(&*buf.get())[..*len] };
                Arc::from(slice)
            }
            HeapStr::Inline { len, bytes, .. } => {
                let slice = unsafe { std::str::from_utf8_unchecked(&bytes[..*len as usize]) };
                Arc::from(slice)
            }
            HeapStr::View {
                base, start, len, ..
            } => {
                if *start == 0 && *len == base.len() {
                    Arc::clone(base)
                } else {
                    Arc::from(&base[*start..*start + *len])
                }
            }
        }
    }

    #[inline]
    fn set_ascii_state(&self, state: u8) {
        match self {
            HeapStr::Shared(_, ascii) => {
                ascii.set(state | (ascii.get() & ascii_flag::INTERNED_BIT))
            }
            HeapStr::Ext { ascii, .. } => {
                ascii.set(state | (ascii.get() & ascii_flag::INTERNED_BIT))
            }
            HeapStr::Inline { ascii, .. } => {
                ascii.set(state | (ascii.get() & ascii_flag::INTERNED_BIT))
            }
            HeapStr::View { ascii, .. } | HeapStr::Trace { ascii, .. } => {
                ascii.set(state | (ascii.get() & ascii_flag::INTERNED_BIT))
            }
        }
    }

    #[inline]
    pub(crate) fn append_short(&mut self, piece: vn_types::VmValue) -> bool {
        const WORD: usize = std::mem::size_of::<u128>();
        let text = piece.sso_bits();
        let added = piece.sso_len();
        let known = |ascii: &std::cell::Cell<u8>| {
            const HIGH_BITS: u128 = u128::from_ne_bytes([0x80; WORD]);
            let keeps = ascii.get() == ascii_flag::YES && text & HIGH_BITS == 0;
            ascii.set(ascii_flag::known(keeps));
        };
        match self {
            HeapStr::Inline { len, ascii, bytes } if ascii.get() != ascii_flag::UNKNOWN => {
                let end = usize::from(*len);
                let Some(room) = bytes.get_mut(end..).filter(|room| room.len() >= added) else {
                    return false;
                };
                if let Some(word) = room.first_chunk_mut::<WORD>() {
                    *word = text.to_le_bytes();
                } else {
                    room[..added].copy_from_slice(&text.to_le_bytes()[..added]);
                }
                *len = (end + added) as u8;
                known(ascii);
                true
            }
            HeapStr::Ext { buf, len, ascii } if ascii.get() != ascii_flag::UNKNOWN => {
                let into = unsafe { (&mut *buf.get()).as_mut_vec() };
                let end = into.len();
                if end != *len || into.capacity() - end < WORD {
                    return false;
                }
                unsafe {
                    let at = into.as_mut_ptr().add(end).cast::<[u8; WORD]>();
                    at.write_unaligned(text.to_le_bytes());
                    into.set_len(end + added);
                }
                *len = end + added;
                known(ascii);
                true
            }
            HeapStr::Inline { .. }
            | HeapStr::Ext { .. }
            | HeapStr::Shared(..)
            | HeapStr::Trace { .. }
            | HeapStr::View { .. } => false,
        }
    }

    pub(crate) fn owned_copy(&self) -> Self {
        let copy = self.clone();
        copy.unmark_interned();
        copy
    }

    #[inline]
    pub(crate) fn is_interned(&self) -> bool {
        match self {
            HeapStr::Shared(_, ascii) => ascii.get() & ascii_flag::INTERNED_BIT != 0,
            HeapStr::Ext { ascii, .. } => ascii.get() & ascii_flag::INTERNED_BIT != 0,
            HeapStr::Inline { ascii, .. } => ascii.get() & ascii_flag::INTERNED_BIT != 0,
            HeapStr::View { ascii, .. } | HeapStr::Trace { ascii, .. } => {
                ascii.get() & ascii_flag::INTERNED_BIT != 0
            }
        }
    }

    #[inline]
    pub(crate) fn mark_interned(&self) {
        match self {
            HeapStr::Shared(_, ascii) => ascii.set(ascii.get() | ascii_flag::INTERNED_BIT),
            HeapStr::Ext { ascii, .. } => ascii.set(ascii.get() | ascii_flag::INTERNED_BIT),
            HeapStr::Inline { ascii, .. } => ascii.set(ascii.get() | ascii_flag::INTERNED_BIT),
            HeapStr::View { ascii, .. } | HeapStr::Trace { ascii, .. } => {
                ascii.set(ascii.get() | ascii_flag::INTERNED_BIT)
            }
        }
    }

    fn unmark_interned(&self) {
        let state = self.ascii_state();
        match self {
            HeapStr::Shared(_, ascii)
            | HeapStr::Ext { ascii, .. }
            | HeapStr::Inline { ascii, .. }
            | HeapStr::Trace { ascii, .. }
            | HeapStr::View { ascii, .. } => ascii.set(state),
        }
    }

    /// A view is a tip while it covers the whole buffer; only tips accept
    /// appends, and every older view keeps denoting its intact prefix.
    #[inline]
    pub(crate) fn is_tip(&self) -> bool {
        match self {
            HeapStr::Ext { buf, len, .. } => unsafe { (&*buf.get()).len() == *len },
            HeapStr::Shared(..)
            | HeapStr::Inline { .. }
            | HeapStr::View { .. }
            | HeapStr::Trace { .. } => false,
        }
    }

    pub(crate) fn external_bytes(&self) -> u64 {
        match self {
            HeapStr::Shared(s, _) => {
                if std::sync::Arc::strong_count(s) == 1 {
                    s.len() as u64
                } else {
                    0
                }
            }
            HeapStr::Ext { buf, .. } => {
                if Rc::strong_count(buf) == 1 {
                    unsafe { (&*buf.get()).capacity() as u64 }
                } else {
                    0
                }
            }
            HeapStr::Trace { calls, .. } => calls.held_bytes(),
            HeapStr::Inline { .. } | HeapStr::View { .. } => 0,
        }
    }
}

impl std::fmt::Debug for HeapStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HeapStr").field(&self.as_str()).finish()
    }
}

impl std::fmt::Display for HeapStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq for HeapStr {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for HeapStr {}

impl std::ops::Deref for HeapStr {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for HeapStr {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<RuntimeString> for HeapStr {
    fn from(s: RuntimeString) -> Self {
        HeapStr::shared(s)
    }
}
