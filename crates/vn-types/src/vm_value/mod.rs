#[derive(Copy, Clone)]
#[repr(C)]
pub struct VmValue {
    tag: u64,
    payload: u64,
}

pub const KIND_MASK: u64 = 0xFF;

pub const KIND_NULL: u64 = 0;
pub const KIND_BOOL: u64 = 1;
pub const KIND_INT: u64 = 2;
pub const KIND_FLOAT: u64 = 3;

pub const KIND_HEAP: u64 = 4;

pub const KIND_SSO: u64 = 5;

pub const KIND_CHAR: u64 = 6;

pub const KIND_U64: u64 = 7;

pub const KIND_F32: u64 = 8;

pub const KIND_ENUM: u64 = 9;

pub const TYPE_SHIFT: u32 = 32;

pub enum FormWord {
    Tag(u64),
    Cell(u8),
    Text,
}

impl FormWord {
    pub const fn of(form: vn_core::ValueForm) -> Self {
        use crate::cell;
        use vn_core::ValueForm;
        match form {
            ValueForm::Null => FormWord::Tag(KIND_NULL),
            ValueForm::Bool => FormWord::Tag(KIND_BOOL),
            ValueForm::Int => FormWord::Tag(KIND_INT),
            ValueForm::Float => FormWord::Tag(KIND_FLOAT),
            ValueForm::Char => FormWord::Tag(KIND_CHAR),
            ValueForm::U64 => FormWord::Tag(KIND_U64),
            ValueForm::F32 => FormWord::Tag(KIND_F32),
            ValueForm::PlainEnum => FormWord::Tag(KIND_ENUM),
            ValueForm::Text => FormWord::Text,
            ValueForm::EnumCell => FormWord::Cell(cell::CELL_KIND_VARIANT),
            ValueForm::Instance => FormWord::Cell(cell::CELL_KIND_INSTANCE),
            ValueForm::Array => FormWord::Cell(cell::CELL_KIND_ARRAY),
            ValueForm::Map => FormWord::Cell(cell::CELL_KIND_MAP),
            ValueForm::Set => FormWord::Cell(cell::CELL_KIND_SET),
            ValueForm::Bytes => FormWord::Cell(cell::CELL_KIND_BYTES),
            ValueForm::Decimal => FormWord::Cell(cell::CELL_KIND_DECIMAL),
            ValueForm::BigInt => FormWord::Cell(cell::CELL_KIND_BIGINT),
        }
    }
}

pub const TOKEN_ELEMENT_SHIFT: u32 = 32;
pub const TOKEN_STORAGE_SHIFT: u32 = 56;
pub const TOKEN_ELEMENT_LIMIT: u32 = 1 << (TOKEN_STORAGE_SHIFT - TOKEN_ELEMENT_SHIFT);

const SSO_LEN_SHIFT: u32 = 8;

pub const SSO_TEXT_SHIFT: u32 = 16;

pub const SSO_MAX_LEN: usize = 8 + (u64::BITS - SSO_TEXT_SHIFT) as usize / 8;

pub const SSO_HIGH_BITS: u64 = 0x8080_8080_8080_8080;

#[inline(always)]
fn pack_word(chunk: &[u8]) -> u64 {
    let n = chunk.len();
    debug_assert!(n <= 8);
    let at = |i: usize| u64::from(chunk[i]);
    let read4 = |i: usize| {
        u64::from(u32::from_le_bytes([
            chunk[i],
            chunk[i + 1],
            chunk[i + 2],
            chunk[i + 3],
        ]))
    };
    match n {
        0 => 0,
        1..=3 => at(0) | (at(n / 2) << (8 * (n / 2))) | (at(n - 1) << (8 * (n - 1))),
        4..=7 => read4(0) | (read4(n - 4) << (8 * (n - 4))),
        _ => u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]),
    }
}

impl VmValue {
    #[inline(always)]
    pub const fn from_raw_parts(tag: u64, payload: u64) -> Self {
        Self { tag, payload }
    }

    #[inline(always)]
    pub const fn raw_tag(self) -> u64 {
        self.tag
    }

    #[inline(always)]
    pub const fn raw_payload(self) -> u64 {
        self.payload
    }

    #[inline(always)]
    pub const fn kind(self) -> u64 {
        self.tag & KIND_MASK
    }

    #[inline(always)]
    pub const fn is_ic_miss(self) -> bool {
        self.tag == u64::MAX
    }

    #[inline(always)]
    pub const fn carries_type(self) -> bool {
        matches!(
            self.tag & KIND_MASK,
            KIND_BOOL | KIND_INT | KIND_FLOAT | KIND_U64 | KIND_F32 | KIND_CHAR | KIND_ENUM
        )
    }

    #[inline(always)]
    pub const fn with_type(self, type_id: u32) -> Self {
        if self.carries_type() {
            Self {
                tag: (self.tag & KIND_MASK) | ((type_id as u64) << TYPE_SHIFT),
                payload: self.payload,
            }
        } else {
            self
        }
    }

    #[inline(always)]
    pub const fn type_bits(self) -> u32 {
        if self.carries_type() {
            (self.tag >> TYPE_SHIFT) as u32
        } else {
            0
        }
    }

    #[inline(always)]
    pub const fn identity_tag(self) -> u64 {
        if self.carries_type() {
            self.tag & KIND_MASK
        } else {
            self.tag
        }
    }

    #[inline(always)]
    pub fn bits_eq(self, other: Self) -> bool {
        self.identity_tag() == other.identity_tag() && self.payload == other.payload
    }

    #[inline(always)]
    pub const fn type_token(
        type_id: u32,
        element: u32,
        storage: Option<vn_core::ArrayStorage>,
    ) -> Self {
        let settled = match storage {
            Some(storage) => storage.bits() as u64 + 1,
            None => 0,
        };
        Self {
            tag: KIND_NULL,
            payload: type_id as u64
                | (element as u64) << TOKEN_ELEMENT_SHIFT
                | settled << TOKEN_STORAGE_SHIFT,
        }
    }

    #[inline(always)]
    pub fn is_heap_text(self) -> bool {
        self.is_cell_of(crate::cell::CELL_KIND_TEXT)
    }

    #[inline(always)]
    fn is_cell_of(self, kind: u8) -> bool {
        self.is_heap()
            && unsafe { *(self.payload as *const u8).add(crate::cell::HEADER_KIND_OFF) == kind }
    }

    pub fn has_form(self, form: vn_core::ValueForm) -> bool {
        match FormWord::of(form) {
            FormWord::Tag(kind) => self.kind() == kind,
            FormWord::Cell(kind) => self.is_cell_of(kind),
            FormWord::Text => self.is_sso() || self.is_heap_text(),
        }
    }

    #[inline(always)]
    pub fn token_type(self) -> Option<u32> {
        (self.is_null() && self.payload != 0).then_some(self.payload as u32)
    }

    #[inline(always)]
    pub const fn null() -> Self {
        Self {
            tag: KIND_NULL,
            payload: 0,
        }
    }

    #[inline(always)]
    pub const fn bool_true() -> Self {
        Self {
            tag: KIND_BOOL,
            payload: 1,
        }
    }

    #[inline(always)]
    pub const fn bool_false() -> Self {
        Self {
            tag: KIND_BOOL,
            payload: 0,
        }
    }

    #[inline(always)]
    pub fn from_bool(b: bool) -> Self {
        Self {
            tag: KIND_BOOL,
            payload: b as u64,
        }
    }

    #[inline(always)]
    pub fn from_int(n: i64) -> Self {
        Self {
            tag: KIND_INT,
            payload: n as u64,
        }
    }

    #[inline(always)]
    pub fn from_u64(n: u64) -> Self {
        Self {
            tag: KIND_U64,
            payload: n,
        }
    }

    #[inline(always)]
    pub fn is_u64(self) -> bool {
        self.kind() == KIND_U64
    }

    #[inline(always)]
    pub fn as_u64(self) -> u64 {
        self.payload
    }

    #[inline(always)]
    pub fn integral(self) -> Option<i128> {
        match self.kind() {
            KIND_INT => Some(i128::from(self.as_int())),
            KIND_U64 => Some(i128::from(self.as_u64())),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn from_int_wrapping(n: i64) -> Self {
        Self::from_int(n)
    }

    #[inline(always)]
    pub fn from_i32(n: i32) -> Self {
        Self::from_int(n as i64)
    }

    #[inline(always)]
    pub fn from_f64(n: f64) -> Self {
        Self {
            tag: KIND_FLOAT,
            payload: n.to_bits(),
        }
    }

    #[inline(always)]
    pub const fn from_variant(class_id: u32, tag: i32) -> Self {
        Self {
            tag: KIND_ENUM,
            payload: ((class_id as u64) << 32) | (tag as u32 as u64),
        }
    }

    #[inline(always)]
    pub fn is_variant(self) -> bool {
        self.kind() == KIND_ENUM
    }

    #[inline(always)]
    pub fn variant_class_id(self) -> u32 {
        (self.payload >> 32) as u32
    }

    #[inline(always)]
    pub fn variant_tag(self) -> i32 {
        self.payload as u32 as i32
    }

    #[inline(always)]
    pub fn from_f32(n: f32) -> Self {
        Self {
            tag: KIND_F32,
            payload: f64::from(n).to_bits(),
        }
    }

    #[inline(always)]
    pub fn from_heap(r: HeapRef) -> Self {
        Self {
            tag: KIND_HEAP,
            payload: r.addr(),
        }
    }

    #[inline(always)]
    pub fn from_char(c: char) -> Self {
        Self {
            tag: KIND_CHAR,
            payload: u64::from(u32::from(c)),
        }
    }

    #[inline(always)]
    pub fn is_char(self) -> bool {
        self.kind() == KIND_CHAR
    }

    #[inline(always)]
    pub fn as_char(self) -> Option<char> {
        if !self.is_char() {
            return None;
        }
        u32::try_from(self.payload).ok().and_then(char::from_u32)
    }

    #[inline(always)]
    pub fn is_f64(self) -> bool {
        matches!(self.kind(), KIND_FLOAT | KIND_F32)
    }

    #[inline(always)]
    pub fn is_f32(self) -> bool {
        self.kind() == KIND_F32
    }

    #[inline(always)]
    pub fn is_null(self) -> bool {
        self.kind() == KIND_NULL
    }

    #[inline(always)]
    pub fn is_bool(self) -> bool {
        self.kind() == KIND_BOOL
    }

    #[inline(always)]
    pub fn is_int(self) -> bool {
        self.kind() == KIND_INT
    }

    #[inline(always)]
    pub fn is_heap(self) -> bool {
        self.kind() == KIND_HEAP
    }

    #[inline(always)]
    pub fn is_sso(self) -> bool {
        self.kind() == KIND_SSO
    }

    #[inline(always)]
    pub fn sso_bits(self) -> u128 {
        u128::from(self.payload) | (u128::from(self.tag >> SSO_TEXT_SHIFT) << 64)
    }

    #[inline(always)]
    pub fn sso_len(self) -> usize {
        ((self.tag >> SSO_LEN_SHIFT) & 0xFF) as usize
    }

    #[inline(always)]
    pub fn sso_char_len(self) -> usize {
        let continuations = |word: u64| (word & (!word << 1) & SSO_HIGH_BITS).count_ones() as usize;
        self.sso_len() - continuations(self.payload) - continuations(self.tag >> SSO_TEXT_SHIFT)
    }

    #[inline(always)]
    pub fn sso_is_ascii(self) -> bool {
        (self.payload | (self.tag >> SSO_TEXT_SHIFT)) & SSO_HIGH_BITS == 0
    }

    #[inline(always)]
    pub fn sso_copy_bytes(self, buf: &mut [u8; SSO_MAX_LEN]) -> usize {
        buf.copy_from_slice(&self.sso_bits().to_le_bytes()[..SSO_MAX_LEN]);
        self.sso_len()
    }

    #[inline(always)]
    pub fn sso_as_str(self, buf: &mut [u8; SSO_MAX_LEN]) -> &str {
        let len = self.sso_copy_bytes(buf);

        unsafe { std::str::from_utf8_unchecked(&buf[..len]) }
    }

    #[inline(always)]
    pub fn as_f64(self) -> f64 {
        f64::from_bits(self.payload)
    }

    #[inline(always)]
    pub fn as_int(self) -> i64 {
        self.payload as i64
    }

    #[inline(always)]
    pub fn as_i32(self) -> i32 {
        self.as_int() as i32
    }

    #[inline(always)]
    pub fn as_bool(self) -> bool {
        self.payload != 0
    }

    #[inline(always)]
    pub fn as_heap(self) -> HeapRef {
        debug_assert!(self.is_heap() && self.payload != 0);
        unsafe { HeapRef::from_addr_unchecked(self.payload) }
    }
}

mod array;
mod cell_vec;
mod heap_ref;
mod packed;
mod traits;
mod vm_array;
mod vm_array_access;
mod vm_array_bulk;

pub use array::{ArrayRepr, BoxedElems};
pub use cell_vec::CellVec;
pub use heap_ref::HeapRef;
pub use packed::{Packed, NARROW_TYPES};
pub use vm_array::VmArray;
pub use vm_array_bulk::Found;
mod convert;
mod sso;

pub fn float_of_width(width: vn_core::FloatKind, value: f64) -> VmValue {
    match width {
        vn_core::FloatKind::F32 => VmValue::from_f32(value as f32),
        vn_core::FloatKind::F64 => VmValue::from_f64(value),
    }
}
