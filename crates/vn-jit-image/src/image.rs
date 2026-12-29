use crate::mem::JitBuffer;
use crate::JitHelpers;
use vn_types::register_meta::SlotKind;
use vn_types::FunctionProto;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Activation {
    Native,
    Framed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AbsSym {
    Helper(u32),
    Literal(u32),
    Shape(u32),
    Native(u32),
    Epoch,
}

pub trait EpochSource {
    fn current_epoch(&self) -> u64;
}

pub struct Resolver<'a> {
    pub helpers: &'a JitHelpers,
    pub proto: &'a FunctionProto,
    pub constants: &'a [vn_types::VmValue],
    pub natives: &'a [u64],
    pub epoch: u64,
}

impl Resolver<'_> {
    pub fn resolve(&self, sym: AbsSym) -> Result<u64, String> {
        Ok(match sym {
            AbsSym::Helper(i) => *self
                .helpers
                .call_targets
                .get(i as usize)
                .ok_or_else(|| format!("reloc: helper #{i} out of range"))?
                as u64,
            AbsSym::Literal(i) => self
                .constants
                .get(i as usize)
                .ok_or_else(|| format!("reloc: literal #{i} out of range"))?
                .raw_payload(),
            AbsSym::Shape(i) => {
                let shape = self
                    .proto
                    .resolved_shape(i as usize)
                    .ok_or_else(|| format!("reloc: shape #{i} unresolved"))?;
                shape.as_ptr() as usize as u64
            }
            AbsSym::Native(i) => {
                let op = *self
                    .natives
                    .get(i as usize)
                    .ok_or_else(|| format!("reloc: native #{i} out of range"))?;
                let callee = (self.helpers.resolve_native_op)(op)
                    .ok_or_else(|| format!("reloc: native op {op} is not registered"))?;
                std::ptr::from_ref(callee) as u64
            }
            AbsSym::Epoch => self.epoch,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeShape {
    pub params: Vec<SlotKind>,
    pub ret: SlotKind,
    pub rest: bool,
}

const KIND_BITS: u64 = 4;
const COUNT_SHIFT: u64 = KIND_BITS;
const PARAMS_SHIFT: u64 = KIND_BITS + 5;
const KIND_MASK: u64 = (1 << KIND_BITS) - 1;
const MAX_ID_PARAMS: usize = ((64 - PARAMS_SHIFT) / KIND_BITS) as usize;

fn kind_code(kind: SlotKind) -> u64 {
    match kind {
        SlotKind::Int => 0,
        SlotKind::Float => 1,
        SlotKind::Bool => 2,
        SlotKind::Str => 3,
        SlotKind::Ref => 4,
        SlotKind::Dynamic => 5,
        SlotKind::Char => 6,
        SlotKind::U64 => 7,
        SlotKind::F32 => 8,
        SlotKind::Variant => 9,
    }
}

fn kind_of(code: u64) -> SlotKind {
    match code {
        0 => SlotKind::Int,
        1 => SlotKind::Float,
        2 => SlotKind::Bool,
        3 => SlotKind::Str,
        4 => SlotKind::Ref,
        5 => SlotKind::Dynamic,
        6 => SlotKind::Char,
        7 => SlotKind::U64,
        8 => SlotKind::F32,
        9 => SlotKind::Variant,
        10.. => unreachable!("a kind code is four bits"),
    }
}

impl std::fmt::Display for NativeShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let params: Vec<String> = self
            .params
            .iter()
            .skip(1)
            .map(|kind| format!("{kind:?}"))
            .collect();
        write!(f, "({}) -> {:?}", params.join(", "), self.ret)
    }
}

impl NativeShape {
    pub fn new(param_kinds: &[SlotKind], return_kind: SlotKind) -> Self {
        let mut params = Vec::with_capacity(param_kinds.len() + 1);
        params.push(SlotKind::Dynamic);
        params.extend_from_slice(param_kinds);
        NativeShape {
            params,
            ret: return_kind,
            rest: false,
        }
    }

    pub fn bundling_rest(mut self) -> Self {
        self.rest = true;
        self
    }

    pub fn of_proto(proto: &FunctionProto) -> Self {
        let shape = Self::new(proto.entry_kinds(), proto.return_kind);
        if proto.is_generator {
            return shape;
        }
        if proto.has_rest() {
            shape.bundling_rest()
        } else {
            shape
        }
    }

    pub fn from_id(id: u64) -> Self {
        let count = (id >> COUNT_SHIFT) & 31;
        Self {
            params: (0..count)
                .map(|i| kind_of((id >> (PARAMS_SHIFT + KIND_BITS * i)) & KIND_MASK))
                .collect(),
            ret: kind_of(id & KIND_MASK),
            rest: id & crate::NATIVE_REST != 0,
        }
    }

    pub fn id(&self) -> Option<u64> {
        if self.params.len() > MAX_ID_PARAMS {
            return None;
        }
        let mut id = kind_code(self.ret) | ((self.params.len() as u64) << COUNT_SHIFT);
        for (i, c) in self.params.iter().enumerate() {
            id |= kind_code(*c) << (PARAMS_SHIFT + KIND_BITS * i as u64);
        }
        if self.rest {
            id |= crate::NATIVE_REST;
        }
        Some(id)
    }
}

#[cfg(target_arch = "x86_64")]
pub fn patch_call(buf: &mut [u8], site: usize, target: usize) -> Result<(), String> {
    let disp = target as i64 - (site as i64 + 4);
    let disp = i32::try_from(disp).map_err(|_| "clif: rel32 out of range".to_string())?;
    buf[site..site + 4].copy_from_slice(&disp.to_le_bytes());
    Ok(())
}

#[cfg(target_arch = "aarch64")]
pub fn patch_call(buf: &mut [u8], site: usize, target: usize) -> Result<(), String> {
    const IMM26_MASK: u32 = 0x03ff_ffff;
    let words = (target as i64 - site as i64) >> 2;
    if !(-(1 << 25)..(1 << 25)).contains(&words) {
        return Err("clif: bl out of range".to_string());
    }
    let word = buf
        .get_mut(site..site + 4)
        .ok_or("clif: call reloc out of bounds")?;
    let instruction = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
    let patched = (instruction & !IMM26_MASK) | (words as u32 & IMM26_MASK);
    word.copy_from_slice(&patched.to_le_bytes());
    Ok(())
}

pub struct InstalledCode {
    pub buffer: JitBuffer,
    unwind_table: Option<*mut std::ffi::c_void>,
    pub entry: *const u8,
    pub raw: *const u8,
    pub host: *const u8,
    pub activation: Activation,
    pub frameless: bool,
}

pub fn native_callable(proto: &FunctionProto, activation: Activation) -> bool {
    activation == Activation::Native
        && !proto.is_async
        && NativeShape::of_proto(proto).id().is_some()
}

impl InstalledCode {
    pub fn host_entry(&self) -> usize {
        self.host as usize
    }

    pub fn native_entry(&self, proto: &FunctionProto) -> (usize, u64) {
        if !native_callable(proto, self.activation) {
            return (0, 0);
        }
        let Some(id) = NativeShape::of_proto(proto).id() else {
            return (0, 0);
        };
        let frameless = if self.frameless {
            crate::NATIVE_FRAMELESS
        } else {
            0
        };
        let generator = if proto.is_generator {
            crate::NATIVE_GENERATOR
        } else {
            0
        };
        (self.raw as usize, id | frameless | generator)
    }
}

impl Drop for InstalledCode {
    fn drop(&mut self) {
        crate::stack_roots::unregister(self.raw as usize);
        if let Some(table) = self.unwind_table {
            crate::mem::unwind::delete_function_table(table);
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CodeImage {
    pub code: Vec<u8>,
    pub wrapper_off: u32,
    pub host_off: Option<u32>,
    pub call_relocs: Vec<(u32, u32)>,
    pub abs_relocs: Vec<(u32, AbsSym)>,
    pub natives: Vec<u64>,
    pub safepoints: Vec<(u32, Box<[u32]>)>,
    pub locations: Vec<(u32, u32)>,
    pub unwind: Vec<UnwindRecord>,
    pub activation: Activation,
    pub frameless: bool,
    #[serde(skip)]
    pub pinned: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct UnwindRecord {
    pub begin: u32,
    pub end: u32,
    pub info: Box<[u8]>,
}

fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}

struct UnwindLayout {
    infos: Vec<usize>,
    table: usize,
    total: usize,
}

impl UnwindLayout {
    fn of(code_len: usize, records: &[UnwindRecord]) -> Self {
        let mut at = align_up(code_len, crate::mem::unwind::UNWIND_ALIGN);
        let mut infos = Vec::with_capacity(records.len());
        for record in records {
            infos.push(at);
            at = align_up(at + record.info.len(), crate::mem::unwind::UNWIND_ALIGN);
        }
        let table = at;
        let total = table + records.len() * crate::mem::unwind::RUNTIME_FUNCTION_SIZE;
        Self {
            infos,
            table,
            total,
        }
    }
}

impl CodeImage {
    pub fn raw_len(&self) -> usize {
        self.wrapper_off as usize
    }

    pub fn code_len(&self) -> usize {
        self.code.len()
    }

    pub fn persistable(&self) -> bool {
        !self.pinned
    }

    pub fn frameless(&self) -> bool {
        self.frameless
    }

    pub fn activation(&self) -> Activation {
        self.activation
    }

    pub fn install(&self, resolver: &Resolver<'_>, owner: usize) -> Result<InstalledCode, String> {
        let natives = Resolver {
            natives: &self.natives,
            ..*resolver
        };
        let layout = UnwindLayout::of(self.code.len(), &self.unwind);
        let mut buf = JitBuffer::new(layout.total.max(16))?;
        {
            let slice = buf.as_mut_slice();
            slice[..self.code.len()].copy_from_slice(&self.code);
            for (i, record) in self.unwind.iter().enumerate() {
                let info_at = layout.infos[i];
                slice[info_at..info_at + record.info.len()].copy_from_slice(&record.info);
                let entry = layout.table + i * crate::mem::unwind::RUNTIME_FUNCTION_SIZE;
                slice[entry..entry + 4].copy_from_slice(&record.begin.to_le_bytes());
                slice[entry + 4..entry + 8].copy_from_slice(&record.end.to_le_bytes());
                slice[entry + 8..entry + 12].copy_from_slice(&(info_at as u32).to_le_bytes());
            }
            for &(site, target) in &self.call_relocs {
                patch_call(slice, site as usize, target as usize)?;
            }
            for &(off, sym) in &self.abs_relocs {
                let value = natives.resolve(sym)?;
                let at = off as usize;
                slice
                    .get_mut(at..at + 8)
                    .ok_or("clif: absolute reloc out of bounds")?
                    .copy_from_slice(&value.to_le_bytes());
            }
        }
        buf.make_executable()?;
        let raw_ptr = buf.as_ptr();
        let safepoints = self
            .safepoints
            .iter()
            .map(|(return_offset, slots)| crate::stack_roots::SafepointMap {
                return_offset: *return_offset,
                slots: slots.clone(),
            })
            .collect();
        crate::stack_roots::register(
            raw_ptr as usize,
            self.code.len(),
            safepoints,
            self.locations.clone(),
            owner,
        );
        let unwind_table = if self.unwind.is_empty() {
            None
        } else {
            let table = unsafe { buf.as_ptr().add(layout.table) } as *mut std::ffi::c_void;
            crate::mem::unwind::add_function_table(table, self.unwind.len() as u32, buf.as_ptr())
                .then_some(table)
        };
        let entry = unsafe { buf.as_ptr().add(self.wrapper_off as usize) };
        let host = match self.host_off {
            Some(off) => unsafe { buf.as_ptr().add(off as usize) },
            None => std::ptr::null(),
        };
        Ok(InstalledCode {
            buffer: buf,
            unwind_table,
            entry,
            raw: raw_ptr,
            host,
            activation: self.activation,
            frameless: self.frameless,
        })
    }
}
