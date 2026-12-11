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
                | HeapObj::EnumVariant(_)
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

fn str_bytes(v: VmValue, heap: &Heap) -> usize {
    if v.is_sso() {
        return v.sso_len();
    }
    if v.is_heap()
        && let Some(HeapObj::Str(s)) = heap.get(v.as_heap())
    {
        return s.byte_len();
    }
    0
}

const NON_STR_LEN_HINT: usize = 8;

#[cold]
fn too_long() -> crate::error::RuntimeError {
    crate::error::RuntimeError::range_error(format!(
        "a string cannot exceed {} bytes",
        vn_core::MAX_STR_BYTES
    ))
}

pub fn str_concat(a: VmValue, b: VmValue, heap: &mut Heap) -> crate::error::VmResult<VmValue> {
    if str_bytes(a, heap) + str_bytes(b, heap) > vn_core::MAX_STR_BYTES {
        return Err(too_long());
    }
    Ok(str_concat_unchecked(a, b, heap))
}

fn str_concat_unchecked(a: VmValue, b: VmValue, heap: &mut Heap) -> VmValue {
    if is_empty_str(a, heap) && is_str(b, heap) {
        return b;
    }
    if is_empty_str(b, heap) && is_str(a, heap) {
        return a;
    }
    if a.is_sso() && b.is_sso() {
        let la = a.sso_len();
        let lb = b.sso_len();
        let total = la + lb;
        if total <= vn_types::vm_value::SSO_MAX_LEN {
            let text = a.sso_bits() | (b.sso_bits() << (la * 8));
            return VmValue::from_sso_bits(total, text);
        }
    }

    if a.is_heap()
        && let Some(HeapObj::Str(hs)) = heap.get(a.as_heap())
        && let HeapStr::Ext { buf, len, ascii } = hs
        && hs.is_tip()
    {
        let buf = Rc::clone(buf);
        let len = *len;
        let a_ascii = ascii.get();

        let sb = heap.str_repr(b);

        let flag = match a_ascii {
            crate::heap::ascii_flag::NO => crate::heap::ascii_flag::NO,
            crate::heap::ascii_flag::YES if sb.is_ascii() => crate::heap::ascii_flag::YES,
            crate::heap::ascii_flag::YES => crate::heap::ascii_flag::NO,
            _ => crate::heap::ascii_flag::UNKNOWN,
        };
        let target_len = len + sb.len();
        let cur_cap = unsafe { (&*buf.get()).capacity() };
        if target_len > cur_cap {
            let new_cap = (cur_cap * 2).max(target_len).max(64);
            unsafe { (*buf.get()).reserve(new_cap - len) };
            let grown = unsafe { (&*buf.get()).capacity() } - cur_cap;
            vn_types::memory::ExternalLedger::grow(grown);
        }
        // Exclusive write: `sb` is owned and every borrow of this buffer taken
        // above has ended, so no shared borrow overlaps the mutation.
        unsafe { (*buf.get()).push_str(&sb) };
        return heap.alloc_str_view(HeapStr::ext(buf, target_len, flag));
    }

    if let Some(v) = heap.alloc_str_concat_inline(a, b) {
        return v;
    }

    let mut out = StrBuf::expecting(parts_len_hint(&[a, b], heap));
    heap.str_repr_into(a, &mut out);
    heap.str_repr_into(b, &mut out);
    fresh_ext(heap, out)
}

fn is_str(v: VmValue, heap: &Heap) -> bool {
    v.is_sso() || (v.is_heap() && matches!(heap.get(v.as_heap()), Some(HeapObj::Str(_))))
}

fn is_empty_str(v: VmValue, heap: &Heap) -> bool {
    if v.is_sso() {
        return v.sso_len() == 0;
    }
    v.is_heap() && matches!(heap.get(v.as_heap()), Some(HeapObj::Str(s)) if s.byte_len() == 0)
}

pub fn str_concat_parts(parts: &[VmValue], heap: &mut Heap) -> crate::error::VmResult<VmValue> {
    let total: usize = parts.iter().map(|p| str_bytes(*p, heap)).sum();
    if total > vn_core::MAX_STR_BYTES {
        return Err(too_long());
    }
    Ok(str_concat_parts_unchecked(parts, heap))
}

fn str_concat_parts_unchecked(parts: &[VmValue], heap: &mut Heap) -> VmValue {
    if parts.is_empty() {
        return VmValue::try_from_sso("").unwrap_or_else(VmValue::null);
    }
    if parts.len() == 2 {
        return str_concat_unchecked(parts[0], parts[1], heap);
    }
    if let Some(v) = sso_pack(parts) {
        return v;
    }
    if let Some(v) = try_append_tip(heap, parts[0], &parts[1..]) {
        return v;
    }
    let mut out = StrBuf::expecting(parts_len_hint(parts, heap));
    for v in parts {
        heap.str_repr_into(*v, &mut out);
    }
    fresh_ext(heap, out)
}

fn sso_pack(parts: &[VmValue]) -> Option<VmValue> {
    let mut total = 0usize;
    for v in parts {
        if !v.is_sso() {
            return None;
        }
        total += v.sso_len();
    }
    if total > vn_types::vm_value::SSO_MAX_LEN {
        return None;
    }
    let mut text = 0u128;
    let mut shift = 0u32;
    for v in parts.iter().filter(|v| v.sso_len() > 0) {
        text |= v.sso_bits() << shift;
        shift += (v.sso_len() * 8) as u32;
    }
    Some(VmValue::from_sso_bits(total, text))
}

fn try_append_tip(heap: &mut Heap, first: VmValue, rest: &[VmValue]) -> Option<VmValue> {
    if !first.is_heap() {
        return None;
    }
    let (buf, len, a_ascii) = match heap.get(first.as_heap()) {
        Some(HeapObj::Str(hs)) => {
            if let HeapStr::Ext { buf, len, ascii } = hs {
                if !hs.is_tip() {
                    return None;
                }
                (Rc::clone(buf), *len, ascii.get())
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let mut appended = StrBuf::new();
    for v in rest {
        heap.str_repr_into(*v, &mut appended);
    }
    let sb = appended.as_str();
    let flag = match a_ascii {
        crate::heap::ascii_flag::NO => crate::heap::ascii_flag::NO,
        crate::heap::ascii_flag::YES if sb.is_ascii() => crate::heap::ascii_flag::YES,
        crate::heap::ascii_flag::YES => crate::heap::ascii_flag::NO,
        _ => crate::heap::ascii_flag::UNKNOWN,
    };
    let target_len = len + sb.len();
    let cur_cap = unsafe { (&*buf.get()).capacity() };
    if target_len > cur_cap {
        let new_cap = (cur_cap * 2).max(target_len).max(64);
        unsafe { (*buf.get()).reserve(new_cap - len) };
        let grown = unsafe { (&*buf.get()).capacity() } - cur_cap;
        vn_types::memory::ExternalLedger::grow(grown);
    }
    // Exclusive write: `sb` is owned and every borrow of this buffer taken
    // above has ended, so no shared borrow overlaps the mutation.
    unsafe { (*buf.get()).push_str(&sb) };
    Some(heap.alloc_str_view(HeapStr::ext(buf, target_len, flag)))
}

fn parts_len_hint(parts: &[VmValue], heap: &Heap) -> usize {
    parts
        .iter()
        .map(|&v| {
            if is_str(v, heap) {
                str_bytes(v, heap)
            } else {
                NON_STR_LEN_HINT
            }
        })
        .sum()
}

fn fresh_ext(heap: &mut Heap, out: StrBuf) -> VmValue {
    let s = out.as_str();
    if s.len() <= INLINE_STR_CAP {
        return heap.alloc_str_view(HeapStr::inline(s));
    }
    let len = s.len();
    let flag = if s.is_ascii() {
        crate::heap::ascii_flag::YES
    } else {
        crate::heap::ascii_flag::NO
    };
    let buf = Rc::new(std::cell::UnsafeCell::new(out.into_appendable()));
    heap.alloc_str_view(HeapStr::ext(buf, len, flag))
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
