use super::cells::SlotState;
use super::obj::HeapObj;
use super::str::{HeapStr, INLINE_STR_CAP};
use super::structs::HeapInner;
use super::text_keys::{Found, TextHash, TextKey};
use crate::value::VmValue;
use std::rc::Rc;
use std::sync::Arc;
use vn_types::{RuntimeString, TextArg, TextSource};

enum StrPart {
    Value(VmValue),
    Owned(HeapStr),
}

fn clamped(whole: &str, byte_start: usize, byte_len: usize) -> &str {
    let start = byte_start.min(whole.len());
    let len = byte_len.min(whole.len() - start);
    &whole[start..start + len]
}

fn part_of(whole: &str, byte_start: usize, byte_len: usize) -> StrPart {
    let part = clamped(whole, byte_start, byte_len);
    if let Some(sso) = VmValue::try_from_sso(part) {
        return StrPart::Value(sso);
    }
    StrPart::Owned(if part.len() <= INLINE_STR_CAP {
        HeapStr::inline(part)
    } else {
        HeapStr::shared(Arc::from(part))
    })
}

enum StrSource {
    Base(Arc<str>, usize, bool),
    Buffer(Rc<std::cell::UnsafeCell<String>>, usize),
    Inline([u8; INLINE_STR_CAP], usize),
}

impl HeapInner {
    pub fn alloc_str(&mut self, s: impl AsRef<str>) -> VmValue {
        let s_ref = s.as_ref();
        if let Some(sso) = VmValue::try_from_sso(s_ref) {
            return sso;
        }
        if let Some(idx) = self.text_keys.find(&self.cells, s_ref).cell() {
            return VmValue::from_heap(idx);
        }
        self.alloc_str_view(HeapStr::shared(Arc::from(s_ref)))
    }

    pub(crate) fn alloc_str_interned(&mut self, s: impl AsRef<str>) -> VmValue {
        let s_ref = s.as_ref();
        if let Some(sso) = VmValue::try_from_sso(s_ref) {
            return sso;
        }
        match self.text_keys.find(&self.cells, s_ref) {
            Found::Key(cell) => VmValue::from_heap(cell),
            Found::Unknown(hash) => self.alloc_text_key(Arc::from(s_ref), hash),
        }
    }

    pub(crate) fn alloc_text_key(&mut self, text: RuntimeString, hash: TextHash) -> VmValue {
        let text = HeapObj::Str(TextKey::default(), HeapStr::shared(text));
        let cell = self.cells.alloc(text, SlotState::Old);
        self.note_old(cell);
        self.text_keys.adopt(&self.cells, cell, hash);
        VmValue::from_heap(cell)
    }

    pub(crate) fn alloc_str_unshared(&mut self, s: &str) -> VmValue {
        if s.len() <= INLINE_STR_CAP {
            return self.alloc_inline_text(s, s.is_ascii());
        }
        self.alloc_str_view(HeapStr::shared(Arc::from(s)))
    }

    pub(crate) fn alloc_str_dynamic(&mut self, s: impl AsRef<str>) -> VmValue {
        let s_ref = s.as_ref();
        if let Some(sso) = VmValue::try_from_sso(s_ref) {
            return sso;
        }
        if s_ref.len() <= INLINE_STR_CAP {
            return self.alloc_inline_text(s_ref, s_ref.is_ascii());
        }
        self.alloc_str_view(HeapStr::shared(Arc::from(s_ref)))
    }

    #[inline]
    pub(crate) fn alloc_inline_text(&mut self, text: &str, ascii: bool) -> VmValue {
        let cell = self.alloc(HeapObj::Str(
            TextKey::default(),
            HeapStr::inline_room(text.len(), ascii),
        ));
        if let HeapObj::Str(_, HeapStr::Inline { bytes, .. }) = self.cells.get_mut(cell) {
            bytes[..text.len()].copy_from_slice(text.as_bytes());
        }
        VmValue::from_heap(cell)
    }

    pub(crate) fn alloc_str_view(&mut self, hs: HeapStr) -> VmValue {
        VmValue::from_heap(self.alloc(HeapObj::Str(TextKey::default(), hs)))
    }

    pub(crate) fn alloc_substr(
        &mut self,
        base: &Arc<str>,
        start: usize,
        len: usize,
        ascii: bool,
    ) -> VmValue {
        let part = &base[start..start + len];
        if len <= INLINE_STR_CAP {
            return self.alloc_str_dynamic(part);
        }
        self.alloc_str_view(HeapStr::view(Arc::clone(base), start, len, ascii))
    }

    pub(crate) fn alloc_native_substr(
        &mut self,
        base: &TextArg<'_>,
        start: usize,
        len: usize,
    ) -> VmValue {
        let whole = base.as_str();
        let start = start.min(whole.len());
        let len = len.min(whole.len() - start);
        match base.source {
            TextSource::Cell(cell) => self.alloc_str_view_of(VmValue::from_heap(cell), start, len),
            TextSource::Short => self.alloc_str_dynamic(&whole[start..start + len]),
        }
    }

    pub(crate) fn alloc_str_view_of(
        &mut self,
        v: VmValue,
        byte_start: usize,
        byte_len: usize,
    ) -> VmValue {
        if v.is_heap()
            && let Some(HeapObj::Str(_, held)) = self.get(v.as_heap())
        {
            let whole = held.as_str();
            let part = clamped(whole, byte_start, byte_len);
            if part.len() <= INLINE_STR_CAP {
                let part = unsafe { &*std::ptr::from_ref(part) };
                return self.alloc_str_dynamic(part);
            }
            let from = part.as_ptr() as usize - whole.as_ptr() as usize;
            let base = match held {
                HeapStr::Shared(base, _) => Some((Arc::clone(base), from)),
                HeapStr::View { base, start, .. } => Some((Arc::clone(base), start + from)),
                HeapStr::Trace { .. } => Some((held.to_shared(), from)),
                HeapStr::Ext { .. } | HeapStr::Inline { .. } => None,
            };
            if let Some((base, start)) = base {
                let part = HeapStr::view(base, start, part.len(), held.is_ascii());
                return self.alloc_str_view(part);
            }
        }
        let mut view = VmValue::null();
        self.str_views_of(v, &[(byte_start, byte_len)], |part| view = part);
        view
    }

    pub(crate) fn str_views_of(
        &mut self,
        v: VmValue,
        ranges: &[(usize, usize)],
        mut sink: impl FnMut(VmValue),
    ) {
        let empty = || VmValue::try_from_sso("").unwrap_or_else(VmValue::null);
        if v.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let whole = v.sso_as_str(&mut buf);
            for &(byte_start, byte_len) in ranges {
                let start = byte_start.min(whole.len());
                let len = byte_len.min(whole.len() - start);
                sink(self.alloc_str_dynamic(&whole[start..start + len]));
            }
            return;
        }
        if let Some(HeapObj::Str(_, hs)) = v.is_heap().then(|| self.get(v.as_heap())).flatten() {
            let whole = hs.as_str();
            let parts = ranges
                .iter()
                .map(|&(start, len)| VmValue::try_from_sso(clamped(whole, start, len)));
            if parts.clone().all(|part| part.is_some()) {
                parts.flatten().for_each(&mut sink);
                return;
            }
        }
        let source = match v.is_heap().then(|| self.get(v.as_heap())).flatten() {
            Some(HeapObj::Str(_, HeapStr::Shared(base, ascii))) => StrSource::Base(
                Arc::clone(base),
                0usize,
                ascii.get() == super::str::ascii_flag::YES,
            ),
            Some(HeapObj::Str(
                _,
                HeapStr::View {
                    base, start, ascii, ..
                },
            )) => StrSource::Base(
                Arc::clone(base),
                *start,
                ascii.get() == super::str::ascii_flag::YES,
            ),
            Some(HeapObj::Str(_, held @ HeapStr::Trace { .. })) => {
                StrSource::Base(held.to_shared(), 0, held.is_ascii())
            }
            Some(HeapObj::Str(_, HeapStr::Ext { buf, len, .. })) => {
                StrSource::Buffer(Rc::clone(buf), *len)
            }
            Some(HeapObj::Str(_, HeapStr::Inline { len, bytes, .. })) => {
                StrSource::Inline(*bytes, *len as usize)
            }
            _ => {
                for _ in ranges {
                    sink(empty());
                }
                return;
            }
        };
        let whole: &str = match &source {
            StrSource::Base(base, base_start, ascii_yes) => {
                for &(byte_start, byte_len) in ranges {
                    let start = base_start + byte_start.min(base.len().saturating_sub(*base_start));
                    let len = byte_len.min(base.len() - start);
                    sink(self.alloc_substr(base, start, len, *ascii_yes));
                }
                return;
            }
            // Transient borrow of the append-only buffer; see `HeapStr::ext`.
            StrSource::Buffer(buf, len) => unsafe { &(&*buf.get())[..*len] },
            // Bytes come from a valid `str` via `HeapStr::inline`.
            StrSource::Inline(bytes, len) => unsafe {
                std::str::from_utf8_unchecked(&bytes[..*len])
            },
        };
        for &(byte_start, byte_len) in ranges {
            sink(match part_of(whole, byte_start, byte_len) {
                StrPart::Value(value) => value,
                StrPart::Owned(owned) => self.alloc_str_view(owned),
            });
        }
    }

    pub fn str_val(&self, nv: VmValue) -> Option<RuntimeString> {
        if nv.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let s = nv.sso_as_str(&mut buf);
            return Some(Arc::from(s));
        }
        if !nv.is_heap() {
            return None;
        }
        if let Some(HeapObj::Str(_, s)) = self.get(nv.as_heap()) {
            return Some(s.to_shared());
        }
        None
    }

    pub(crate) fn is_string(&self, nv: VmValue) -> bool {
        if nv.is_sso() {
            return true;
        }
        if nv.is_heap() {
            return matches!(self.get(nv.as_heap()), Some(HeapObj::Str(..)));
        }
        false
    }

    pub(crate) fn str_owned(&self, nv: VmValue) -> Option<String> {
        if nv.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let s = nv.sso_as_str(&mut buf);
            return Some(s.to_owned());
        }
        if nv.is_heap()
            && let Some(HeapObj::Str(_, s)) = self.get(nv.as_heap())
        {
            return Some(s.to_string());
        }
        None
    }

    pub(crate) fn str_repr_borrowed<'a>(&'a self, nv: VmValue) -> std::borrow::Cow<'a, str> {
        if nv.is_heap()
            && let Some(HeapObj::Str(_, s)) = self.get(nv.as_heap())
        {
            return std::borrow::Cow::Borrowed(s.as_ref());
        }
        std::borrow::Cow::Owned(self.str_repr(nv))
    }

    pub(crate) fn str_repr_into<W: std::fmt::Write>(&self, nv: VmValue, out: &mut W) {
        if nv.is_null() {
            let _ = out.write_str("null");
        } else if nv.is_bool() {
            let _ = out.write_str(if nv.as_bool() { "true" } else { "false" });
        } else if nv.is_int() {
            let _ = out.write_str(itoa::Buffer::new().format(nv.as_int()));
        } else if nv.is_u64() {
            let _ = write!(out, "{}", nv.as_u64());
        } else if nv.is_f32() {
            let _ = vn_core::write_f32(out, nv.as_f64() as f32);
        } else if nv.is_f64() {
            let _ = vn_core::write_float(out, nv.as_f64());
        } else if nv.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let _ = out.write_str(nv.sso_as_str(&mut buf));
        } else if nv.is_heap() {
            if let Some(HeapObj::Str(_, s)) = self.get(nv.as_heap()) {
                let _ = out.write_str(s.as_ref());
                return;
            }
            let _ = out.write_str(&self.str_repr(nv));
        } else {
            let _ = out.write_str(&self.str_repr(nv));
        }
    }
}

fn one_char(c: char) -> VmValue {
    let mut buf = [0u8; 4];
    VmValue::try_from_sso(c.encode_utf8(&mut buf)).unwrap_or_else(VmValue::null)
}

impl HeapInner {
    pub(crate) fn char_at(&self, text: VmValue, index: i64) -> VmValue {
        let Ok(at) = usize::try_from(index) else {
            return VmValue::null();
        };
        if text.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let short = text.sso_as_str(&mut buf);
            let found = if short.is_ascii() {
                short.as_bytes().get(at).map(|byte| *byte as char)
            } else {
                short.chars().nth(at)
            };
            return found.map_or_else(VmValue::null, one_char);
        }
        if !text.is_heap() {
            return VmValue::null();
        }
        let Some(HeapObj::Str(_, long)) = self.get(text.as_heap()) else {
            return VmValue::null();
        };
        let found = if long.is_ascii() {
            long.as_str().as_bytes().get(at).map(|byte| *byte as char)
        } else {
            long.as_str().chars().nth(at)
        };
        found.map_or_else(VmValue::null, one_char)
    }
}
