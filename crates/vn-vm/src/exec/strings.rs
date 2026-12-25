use crate::heap::{Heap, HeapObj, HeapStr, INLINE_STR_CAP};
use crate::strbuf::StrBuf;
use crate::value::VmValue;
use std::rc::Rc;

pub(crate) fn fast_length(val: VmValue, heap: &Heap) -> Option<VmValue> {
    if val.is_sso() {
        return Some(VmValue::from_i32(val.sso_char_len() as i32));
    }
    if val.is_heap() {
        match heap.get(val.as_heap()) {
            Some(HeapObj::Str(s)) => {
                return Some(VmValue::from_i32(s.char_len() as i32));
            }
            Some(HeapObj::Array(arr)) => {
                return Some(VmValue::from_int(arr.len() as i64));
            }
            Some(
                HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => {}
        }
    }
    None
}

fn text_bytes(v: VmValue, heap: &Heap) -> Option<usize> {
    if v.is_sso() {
        return Some(v.sso_len());
    }
    if v.is_heap()
        && let Some(HeapObj::Str(s)) = heap.get(v.as_heap())
    {
        return Some(s.byte_len());
    }
    None
}

const NON_STR_LEN_HINT: usize = 8;

#[cold]
fn too_long() -> crate::error::RuntimeError {
    crate::error::RuntimeError::range_error(format!(
        "a string cannot exceed {} bytes",
        vn_core::MAX_STR_BYTES
    ))
}

#[inline(always)]
fn with_piece<R>(v: VmValue, heap: &Heap, take: impl FnOnce(&str, bool) -> R) -> R {
    if v.is_sso() {
        let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
        let text = v.sso_as_str(&mut buf);
        return take(text, text.is_ascii());
    }
    if v.is_heap()
        && let Some(HeapObj::Str(s)) = heap.get(v.as_heap())
    {
        return take(s.as_str(), s.is_ascii());
    }
    if v.is_int() {
        return take(itoa::Buffer::new().format(v.as_int()), true);
    }
    let mut written = StrBuf::new();
    heap.str_repr_into(v, &mut written);
    take(written.as_str(), written.as_str().is_ascii())
}

pub fn str_concat(a: VmValue, b: VmValue, heap: &mut Heap) -> crate::error::VmResult<VmValue> {
    str_concat_parts(&[a, b], heap)
}

#[inline]
pub fn str_concat_parts(parts: &[VmValue], heap: &mut Heap) -> crate::error::VmResult<VmValue> {
    if let Some(v) = sso_pack(parts) {
        return Ok(v);
    }
    let mut total = 0;
    let mut filled = 0;
    let mut last = VmValue::null();
    for &v in parts {
        let bytes = text_bytes(v, heap);
        if bytes != Some(0) {
            filled += 1;
            last = v;
        }
        total += bytes.unwrap_or(NON_STR_LEN_HINT);
    }
    if total > vn_core::MAX_STR_BYTES {
        return Err(too_long());
    }
    if filled == 1 && text_bytes(last, heap).is_some() {
        return Ok(last);
    }
    if total <= INLINE_STR_CAP
        && let Some(v) = join_inline(parts, heap)
    {
        return Ok(v);
    }
    if let Some(v) = append_to_tip(parts, total, heap) {
        return Ok(v);
    }
    let joined = join_appendable(parts, total, heap);
    Ok(heap.alloc_str_view(joined))
}

fn sso_pack(parts: &[VmValue]) -> Option<VmValue> {
    let mut total = 0usize;
    let mut text = 0u128;
    for v in parts {
        if !v.is_sso() {
            return None;
        }
        let len = v.sso_len();
        if total + len > vn_types::vm_value::SSO_MAX_LEN {
            return None;
        }
        text |= v.sso_bits() << (total * 8);
        total += len;
    }
    Some(VmValue::from_sso_bits(total, text))
}

fn join_inline(parts: &[VmValue], heap: &mut Heap) -> Option<VmValue> {
    let mut bytes = [0u8; INLINE_STR_CAP];
    let mut len = 0;
    let mut ascii = true;
    for &v in parts {
        with_piece(v, heap, |piece, piece_ascii| {
            bytes
                .get_mut(len..len + piece.len())?
                .copy_from_slice(piece.as_bytes());
            len += piece.len();
            ascii &= piece_ascii;
            Some(())
        })?;
    }
    Some(heap.alloc_str_inline(bytes, len, ascii))
}

type Appendable = Rc<std::cell::UnsafeCell<String>>;

fn make_room(buf: &Appendable, extra: usize) {
    let text = unsafe { &mut *buf.get() };
    let before = text.capacity();
    if text.len() + extra > before {
        text.reserve(extra.max(before));
        vn_types::memory::ExternalLedger::grow(text.capacity() - before);
    }
}

fn push_piece(buf: &Appendable, v: VmValue, heap: &Heap) -> bool {
    make_room(buf, text_bytes(v, heap).unwrap_or(0));
    with_piece(v, heap, |piece, ascii| {
        if text_bytes(v, heap).is_none() {
            make_room(buf, piece.len());
        }
        unsafe {
            let into = (&mut *buf.get()).as_mut_vec();
            let end = into.len();
            std::ptr::copy_nonoverlapping(piece.as_ptr(), into.as_mut_ptr().add(end), piece.len());
            into.set_len(end + piece.len());
        }
        ascii
    })
}

fn text_of(v: VmValue, heap: &Heap) -> Option<&HeapStr> {
    if v.is_heap()
        && let Some(HeapObj::Str(text)) = heap.get(v.as_heap())
    {
        return Some(text);
    }
    None
}

fn tip_of(text: &HeapStr) -> Option<Appendable> {
    match text {
        HeapStr::Ext { buf, .. } if text.is_tip() => Some(Rc::clone(buf)),
        HeapStr::Ext { .. }
        | HeapStr::Shared(..)
        | HeapStr::Inline { .. }
        | HeapStr::Trace { .. }
        | HeapStr::View { .. } => None,
    }
}

fn append_to_tip(parts: &[VmValue], total: usize, heap: &mut Heap) -> Option<VmValue> {
    let (&first, rest) = parts.split_first()?;
    let text = text_of(first, heap)?;
    let buf = tip_of(text)?;
    let mut ascii = text.is_ascii();
    make_room(&buf, total - text.byte_len());
    for &v in rest {
        ascii &= push_piece(&buf, v, heap);
    }
    Some(heap.alloc_str_view(appendable_text(buf, ascii)))
}

fn join_appendable(parts: &[VmValue], total: usize, heap: &Heap) -> HeapStr {
    const MIN_CAPACITY: usize = 64;
    let mut out = String::with_capacity((total * 2).max(MIN_CAPACITY));
    let mut ascii = true;
    for &v in parts {
        with_piece(v, heap, |piece, piece_ascii| {
            out.push_str(piece);
            ascii &= piece_ascii;
        });
    }
    appendable_text(Rc::new(std::cell::UnsafeCell::new(out)), ascii)
}

fn appendable_text(buf: Appendable, ascii: bool) -> HeapStr {
    let len = unsafe { (&*buf.get()).len() };
    HeapStr::ext(buf, len, crate::heap::ascii_flag::known(ascii))
}

pub fn str_own(v: VmValue, heap: &mut Heap) -> VmValue {
    match text_of(v, heap).map(HeapStr::owned_copy) {
        Some(copy) => heap.alloc_str_view(copy),
        None => v,
    }
}

#[inline(always)]
pub fn str_append(
    into: VmValue,
    piece: VmValue,
    heap: &mut Heap,
) -> crate::error::VmResult<VmValue> {
    if piece.is_sso() {
        if into.is_sso() {
            let (held, added) = (into.sso_len(), piece.sso_len());
            if held + added <= vn_types::vm_value::SSO_MAX_LEN {
                let text = into.sso_bits() | (piece.sso_bits() << (held * 8));
                return Ok(VmValue::from_sso_bits(held + added, text));
            }
        } else if into.is_heap()
            && let Some(HeapObj::Str(text)) = heap.get_mut(into.as_heap())
            && text.append_short(piece)
        {
            return Ok(into);
        }
    }
    append_growing(into, piece, heap)
}

#[inline(never)]
fn append_growing(
    into: VmValue,
    piece: VmValue,
    heap: &mut Heap,
) -> crate::error::VmResult<VmValue> {
    if text_of(into, heap).is_none() {
        let joined = str_concat(into, piece, heap)?;
        return Ok(if joined.is_heap() && joined.bits_eq(piece) {
            str_own(joined, heap)
        } else {
            joined
        });
    }
    let piece = if piece.is_int() {
        to_string(piece, heap)
    } else {
        piece
    };
    let Some(text) = text_of(into, heap) else {
        return Ok(into);
    };
    let total = text.byte_len() + text_bytes(piece, heap).unwrap_or(NON_STR_LEN_HINT);
    if total > vn_core::MAX_STR_BYTES {
        return Err(too_long());
    }
    let grown = match tip_of(text) {
        Some(buf) => {
            let ascii = text.is_ascii();
            let ascii = push_piece(&buf, piece, heap) && ascii;
            appendable_text(buf, ascii)
        }
        None => {
            if append_inline(into, piece, heap) {
                return Ok(into);
            }
            let joined = join_appendable(&[into, piece], total, heap);
            vn_types::memory::ExternalLedger::grow(joined.external_bytes() as usize);
            joined
        }
    };
    if let Some(HeapObj::Str(text)) = heap.get_mut(into.as_heap()) {
        *text = grown;
    }
    Ok(into)
}

fn append_inline(into: VmValue, piece: VmValue, heap: &mut Heap) -> bool {
    let mut held = [0u8; INLINE_STR_CAP];
    let copied = with_piece(piece, heap, |piece, ascii| {
        held.get_mut(..piece.len())?
            .copy_from_slice(piece.as_bytes());
        Some((piece.len(), ascii))
    });
    let Some((added, added_ascii)) = copied else {
        return false;
    };
    let Some(HeapObj::Str(text)) = heap.get_mut(into.as_heap()) else {
        return false;
    };
    let whole_ascii = text.is_ascii() && added_ascii;
    let HeapStr::Inline { len, ascii, bytes } = text else {
        return false;
    };
    let end = usize::from(*len);
    let Some(room) = bytes.get_mut(end..end + added) else {
        return false;
    };
    room.copy_from_slice(&held[..added]);
    *len = (end + added) as u8;
    ascii.set(crate::heap::ascii_flag::known(whole_ascii));
    true
}

pub fn to_string(val: VmValue, heap: &mut Heap) -> VmValue {
    if val.is_sso() {
        return val;
    }
    if val.is_int() {
        let mut digits = itoa::Buffer::new();
        let s = digits.format(val.as_int());
        if let Some(sso) = VmValue::try_from_sso(s) {
            return sso;
        }
        return heap.alloc_str_dynamic(s);
    }
    if val.is_bool() {
        return if val.as_bool() {
            VmValue::try_from_sso("true").unwrap()
        } else {
            VmValue::try_from_sso("false").unwrap()
        };
    }
    if val.is_null() {
        return VmValue::try_from_sso("null").unwrap();
    }
    if val.is_heap()
        && let Some(HeapObj::Str(_)) = heap.get(val.as_heap())
    {
        return val;
    }
    let s = heap.str_repr(val);
    heap.alloc_str_dynamic(s)
}
