use super::{ArrayRepr, BoxedElems, CellVec, Packed, VmArray, VmValue};

pub enum Found {
    At(usize),
    Absent,
    Unsupported,
}

fn find_in<T: Copy + PartialEq>(items: &[T], needle: T, from_end: bool) -> Option<usize> {
    if from_end {
        vn_simd::rfind(items, needle)
    } else {
        vn_simd::find(items, needle)
    }
}

fn find_nan<T: Copy>(items: &[T], from_end: bool, is_nan: fn(T) -> bool) -> Option<usize> {
    if from_end {
        items.iter().rposition(|&item| is_nan(item))
    } else {
        items.iter().position(|&item| is_nan(item))
    }
}

fn found(at: Option<usize>) -> Found {
    at.map_or(Found::Absent, Found::At)
}

fn find_narrow<T>(items: &[T], needle: VmValue, from_end: bool) -> Found
where
    T: Copy + PartialEq + TryFrom<i64>,
{
    if !needle.is_int() {
        return Found::Unsupported;
    }
    match T::try_from(needle.as_int()) {
        Ok(value) => found(find_in(items, value, from_end)),
        Err(_) => Found::Absent,
    }
}

impl ArrayRepr {
    pub fn filled(value: VmValue, len: usize) -> ArrayRepr {
        fn repeat<T: Packed>(value: VmValue, len: usize) -> Option<ArrayRepr> {
            let packed = T::pack(value)?;
            Some(T::wrap(CellVec::from_vec(vec![packed; len])))
        }
        let packed = match ArrayRepr::infer_storage(&[value]) {
            vn_core::ArrayStorage::Int => repeat::<i64>(value, len),
            vn_core::ArrayStorage::Float => repeat::<f64>(value, len),
            vn_core::ArrayStorage::Char => repeat::<char>(value, len),
            vn_core::ArrayStorage::Bool => repeat::<bool>(value, len),
            vn_core::ArrayStorage::U64 => repeat::<u64>(value, len),
            vn_core::ArrayStorage::Ref => repeat::<super::HeapRef>(value, len),
            vn_core::ArrayStorage::Boxed
            | vn_core::ArrayStorage::I8
            | vn_core::ArrayStorage::U8
            | vn_core::ArrayStorage::I16
            | vn_core::ArrayStorage::U16
            | vn_core::ArrayStorage::I32
            | vn_core::ArrayStorage::U32
            | vn_core::ArrayStorage::F32 => None,
        };
        packed.unwrap_or_else(|| {
            ArrayRepr::Boxed(BoxedElems::new(CellVec::from_vec(vec![value; len])))
        })
    }
}

impl VmArray {
    pub fn find(&self, needle: VmValue, from_end: bool) -> Found {
        match self.repr() {
            ArrayRepr::I64(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::I8(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::U8(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::I16(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::U16(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::I32(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::U32(items) => find_narrow(items.as_slice(), needle, from_end),
            ArrayRepr::U64(items) => match <u64 as Packed>::pack(needle) {
                Some(value) => found(find_in(items.as_slice(), value, from_end)),
                None => Found::Unsupported,
            },
            ArrayRepr::F64(items) => {
                if !needle.is_f64() {
                    return Found::Unsupported;
                }
                if needle.as_f64().is_nan() {
                    return found(find_nan(items.as_slice(), from_end, f64::is_nan));
                }
                found(find_in(items.as_slice(), needle.as_f64(), from_end))
            }
            ArrayRepr::F32(items) => {
                if !needle.is_f64() {
                    return Found::Unsupported;
                }
                if needle.as_f64().is_nan() {
                    return found(find_nan(items.as_slice(), from_end, f32::is_nan));
                }
                match <f32 as Packed>::pack(needle) {
                    Some(value) => found(find_in(items.as_slice(), value, from_end)),
                    None => Found::Absent,
                }
            }
            ArrayRepr::Char(items) => match needle.as_char() {
                Some(value) => found(find_in(items.as_slice(), value, from_end)),
                None => Found::Unsupported,
            },
            ArrayRepr::Bool(items) => {
                if !needle.is_bool() {
                    return Found::Unsupported;
                }
                found(find_in(items.as_slice(), needle.as_bool(), from_end))
            }
            ArrayRepr::Boxed(_) | ArrayRepr::Ref(_) => Found::Unsupported,
        }
    }

    pub fn sort_natural(&self) -> bool {
        match self.repr_mut() {
            ArrayRepr::I64(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::U64(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::I8(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::U8(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::I16(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::U16(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::I32(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::U32(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::Char(items) => items.as_mut_slice().sort_unstable(),
            ArrayRepr::F64(items) => items
                .as_mut_slice()
                .sort_unstable_by(|a, b| vn_core::float_order(*a, *b)),
            ArrayRepr::F32(items) => items
                .as_mut_slice()
                .sort_unstable_by(|a, b| vn_core::float_order(f64::from(*a), f64::from(*b))),
            ArrayRepr::Boxed(_) | ArrayRepr::Bool(_) | ArrayRepr::Ref(_) => return false,
        }
        true
    }

    pub fn append(&self, other: &VmArray, spare: usize) -> bool {
        fn join<T: Copy>(into: &mut CellVec<T>, from: &[T], spare: usize) {
            if into.capacity() - into.len() < from.len() {
                let before = into.heap_capacity();
                into.reserve(from.len() + spare);
                let grown = into.heap_capacity() - before;
                crate::memory::ExternalLedger::grow(grown * std::mem::size_of::<T>());
            }
            into.extend_from_slice(from);
        }
        fn join_packed<T: Packed>(into: &VmArray, from: &[T], spare: usize) -> bool {
            if into.is_empty() && T::items_mut(into.repr_mut()).is_none() {
                *into.repr_mut() = T::wrap(CellVec::new());
            }
            T::items_mut(into.repr_mut())
                .map(|items| join(items, from, spare))
                .is_some()
        }
        if self == other {
            return false;
        }
        crate::match_repr!(
            other.repr(),
            items => items.is_empty() || join_packed(self, items.as_slice(), spare),
            boxed(boxed) => match self.repr_mut() {
                ArrayRepr::Boxed(into)
                    if ArrayRepr::infer_storage(boxed) == vn_core::ArrayStorage::Boxed =>
                {
                    join(&mut into.items, boxed, spare);
                    true
                }
                ArrayRepr::Boxed(_)
                | ArrayRepr::I64(_)
                | ArrayRepr::F64(_)
                | ArrayRepr::Char(_)
                | ArrayRepr::Bool(_)
                | ArrayRepr::Ref(_)
                | ArrayRepr::I8(_)
                | ArrayRepr::U8(_)
                | ArrayRepr::I16(_)
                | ArrayRepr::U16(_)
                | ArrayRepr::I32(_)
                | ArrayRepr::U32(_)
                | ArrayRepr::F32(_)
                | ArrayRepr::U64(_) => false,
            },
        )
    }

    pub fn holds_references(&self) -> bool {
        match self.repr() {
            ArrayRepr::Boxed(_) | ArrayRepr::Ref(_) => true,
            ArrayRepr::I64(_)
            | ArrayRepr::F64(_)
            | ArrayRepr::Char(_)
            | ArrayRepr::Bool(_)
            | ArrayRepr::I8(_)
            | ArrayRepr::U8(_)
            | ArrayRepr::I16(_)
            | ArrayRepr::U16(_)
            | ArrayRepr::I32(_)
            | ArrayRepr::U32(_)
            | ArrayRepr::F32(_)
            | ArrayRepr::U64(_) => false,
        }
    }

    pub fn reserve(&self, additional: usize) {
        fn grow<T: Copy>(items: &mut CellVec<T>, additional: usize) {
            let before = items.heap_capacity();
            items.reserve(additional);
            let after = items.heap_capacity();
            if after > before {
                crate::memory::ExternalLedger::grow((after - before) * std::mem::size_of::<T>());
            }
        }
        match self.repr_mut() {
            ArrayRepr::Boxed(items) => grow(&mut items.items, additional),
            ArrayRepr::I64(items) => grow(items, additional),
            ArrayRepr::F64(items) => grow(items, additional),
            ArrayRepr::Char(items) => grow(items, additional),
            ArrayRepr::Bool(items) => grow(items, additional),
            ArrayRepr::Ref(items) => grow(items, additional),
            ArrayRepr::I8(items) => grow(items, additional),
            ArrayRepr::U8(items) => grow(items, additional),
            ArrayRepr::I16(items) => grow(items, additional),
            ArrayRepr::U16(items) => grow(items, additional),
            ArrayRepr::I32(items) => grow(items, additional),
            ArrayRepr::U32(items) => grow(items, additional),
            ArrayRepr::F32(items) => grow(items, additional),
            ArrayRepr::U64(items) => grow(items, additional),
        }
    }

    pub fn fill_range(&self, value: VmValue, start: usize, end: usize) -> bool {
        fn fill<T: Packed>(
            items: &mut CellVec<T>,
            value: VmValue,
            start: usize,
            end: usize,
        ) -> bool {
            let Some(packed) = T::pack(value) else {
                return false;
            };
            match items.as_mut_slice().get_mut(start..end) {
                Some(range) => {
                    range.fill(packed);
                    true
                }
                None => false,
            }
        }
        match self.repr_mut() {
            ArrayRepr::I64(items) => fill(items, value, start, end),
            ArrayRepr::F64(items) => fill(items, value, start, end),
            ArrayRepr::Char(items) => fill(items, value, start, end),
            ArrayRepr::Bool(items) => fill(items, value, start, end),
            ArrayRepr::I8(items) => fill(items, value, start, end),
            ArrayRepr::U8(items) => fill(items, value, start, end),
            ArrayRepr::I16(items) => fill(items, value, start, end),
            ArrayRepr::U16(items) => fill(items, value, start, end),
            ArrayRepr::I32(items) => fill(items, value, start, end),
            ArrayRepr::U32(items) => fill(items, value, start, end),
            ArrayRepr::F32(items) => fill(items, value, start, end),
            ArrayRepr::U64(items) => fill(items, value, start, end),
            ArrayRepr::Boxed(_) | ArrayRepr::Ref(_) => false,
        }
    }

    pub fn reverse_in_place(&self) -> bool {
        match self.repr_mut() {
            ArrayRepr::I64(items) => items.as_mut_slice().reverse(),
            ArrayRepr::F64(items) => items.as_mut_slice().reverse(),
            ArrayRepr::Char(items) => items.as_mut_slice().reverse(),
            ArrayRepr::Bool(items) => items.as_mut_slice().reverse(),
            ArrayRepr::I8(items) => items.as_mut_slice().reverse(),
            ArrayRepr::U8(items) => items.as_mut_slice().reverse(),
            ArrayRepr::I16(items) => items.as_mut_slice().reverse(),
            ArrayRepr::U16(items) => items.as_mut_slice().reverse(),
            ArrayRepr::I32(items) => items.as_mut_slice().reverse(),
            ArrayRepr::U32(items) => items.as_mut_slice().reverse(),
            ArrayRepr::F32(items) => items.as_mut_slice().reverse(),
            ArrayRepr::U64(items) => items.as_mut_slice().reverse(),
            ArrayRepr::Boxed(_) | ArrayRepr::Ref(_) => return false,
        }
        true
    }

    pub fn slice_repr(&self, start: usize, end: usize) -> ArrayRepr {
        fn copy<T: Packed>(items: &CellVec<T>, start: usize, end: usize) -> ArrayRepr {
            T::wrap(CellVec::from_vec(items.as_slice()[start..end].to_vec()))
        }
        match self.repr() {
            ArrayRepr::I64(items) => copy(items, start, end),
            ArrayRepr::F64(items) => copy(items, start, end),
            ArrayRepr::Char(items) => copy(items, start, end),
            ArrayRepr::Bool(items) => copy(items, start, end),
            ArrayRepr::Ref(items) => copy(items, start, end),
            ArrayRepr::I8(items) => copy(items, start, end),
            ArrayRepr::U8(items) => copy(items, start, end),
            ArrayRepr::I16(items) => copy(items, start, end),
            ArrayRepr::U16(items) => copy(items, start, end),
            ArrayRepr::I32(items) => copy(items, start, end),
            ArrayRepr::U32(items) => copy(items, start, end),
            ArrayRepr::F32(items) => copy(items, start, end),
            ArrayRepr::U64(items) => copy(items, start, end),
            ArrayRepr::Boxed(items) => ArrayRepr::boxed(items.as_slice()[start..end].to_vec()),
        }
    }

    /// Copies `start..end` to `data`. The caller guarantees `cap` writable
    /// slots, at least as many as the range holds, that outlive the result.
    #[inline(always)]
    pub unsafe fn slice_inline(
        &self,
        start: usize,
        end: usize,
        data: *mut u8,
        cap: usize,
    ) -> ArrayRepr {
        #[inline(always)]
        unsafe fn copy<T: Copy>(range: &[T], data: *mut u8, cap: usize) -> CellVec<T> {
            let into = data as *mut T;
            unsafe {
                std::ptr::copy_nonoverlapping(range.as_ptr(), into, range.len());
                CellVec::inline(into, range.len(), cap)
            }
        }
        macro_rules! copied {
            ($items:expr) => {
                Packed::wrap(unsafe { copy(&$items.as_slice()[start..end], data, cap) })
            };
        }
        match self.repr() {
            ArrayRepr::I64(items) => copied!(items),
            ArrayRepr::F64(items) => copied!(items),
            ArrayRepr::Char(items) => copied!(items),
            ArrayRepr::Bool(items) => copied!(items),
            ArrayRepr::Ref(items) => copied!(items),
            ArrayRepr::I8(items) => copied!(items),
            ArrayRepr::U8(items) => copied!(items),
            ArrayRepr::I16(items) => copied!(items),
            ArrayRepr::U16(items) => copied!(items),
            ArrayRepr::I32(items) => copied!(items),
            ArrayRepr::U32(items) => copied!(items),
            ArrayRepr::F32(items) => copied!(items),
            ArrayRepr::U64(items) => copied!(items),
            ArrayRepr::Boxed(items) => ArrayRepr::Boxed(BoxedElems::new(unsafe {
                copy(&items.as_slice()[start..end], data, cap)
            })),
        }
    }
}
