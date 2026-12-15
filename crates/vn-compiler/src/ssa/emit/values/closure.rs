use crate::ssa::ir::{BlockId, Value};
use crate::OptError;
use std::rc::Rc;
use std::sync::Arc;
use vn_core::OpCode;
use vn_types::chunk::{Chunk, PoolEntry};

type Result<T> = std::result::Result<T, OptError>;

pub(super) fn emit_make_closure(
    chunk: &mut Chunk,
    d: u8,
    func: u32,
    upvalues: &[vn_types::ssa::SsaUpvalue],
    source_file: &Arc<str>,
    nparams: usize,
    closure_const: &mut Option<u16>,
    line: u32,
    scope: &crate::from_tir::compile::ModuleScope,
) -> Result<()> {
    let proto = crate::from_tir::compile::compile_closure(scope, func, source_file.clone())?;
    let idx = chunk.add_constant(PoolEntry::Function(Rc::new(proto)));
    *closure_const = Some(idx);
    if upvalues.is_empty() {
        chunk.write(Chunk::pack_op(OpCode::LoadStaticFn, d), line);
        chunk.write(idx, line);
    } else {
        let uv_count = upvalues.len() as u8;
        chunk.emit(OpCode::MakeClosure, line);
        chunk.write(Chunk::pack(d, uv_count), line);
        chunk.write(idx, line);
        for uv in upvalues {
            let source = match uv {
                vn_types::ssa::SsaUpvalue::Captured(var) => vn_types::UpvalueSource::Local(
                    u32::from(super::super::regs::var_reg(*var, nparams)),
                ),
                vn_types::ssa::SsaUpvalue::Inherited(idx) => {
                    vn_types::UpvalueSource::Inherited(*idx)
                }
            };
            let word = source.to_bytecode().ok_or(OptError::Unsupported(
                "ssa-emit: closure upvalue index exceeds u8",
            ))?;
            chunk.write(word, line);
        }
    }
    Ok(())
}

pub(super) fn emit_make_class(
    chunk: &mut Chunk,
    d: u8,
    name: &Arc<str>,
    super_class: Option<Value>,
    reg: &[u8],
    line: u32,
) {
    let name_idx = chunk.add_str(name);
    let super_reg = super_class.map(|sc| reg[sc.0 as usize]).unwrap_or(0);
    chunk.emit_rrc(OpCode::MakeClass, d, super_reg, name_idx, line);
}

pub(super) fn emit_make_enum_variant(
    chunk: &mut Chunk,
    d: u8,
    def: &Arc<vn_types::value::VariantDef>,
    class: u8,
    line: u32,
) {
    let def_idx = chunk.add_variant(Arc::clone(def));
    chunk.emit(OpCode::MakeEnumVariant, line);
    chunk.write(Chunk::pack(d, class), line);
    chunk.write(def_idx, line);
}

pub(in crate::ssa::emit) fn emit_try(
    chunk: &mut Chunk,
    d: u8,
    handler: BlockId,
    fixups: &mut Vec<(usize, BlockId)>,
    line: u32,
) {
    chunk.emit(OpCode::Try, line);
    chunk.write(Chunk::pack(d, 0), line);
    let pos = chunk.code.len();
    chunk.write(0xFFFF, line);
    chunk.write(0xFFFF, line);
    fixups.push((pos, handler));
}

pub(super) fn emit_await(chunk: &mut Chunk, d: u8, operand: Value, reg: &[u8], line: u32) {
    chunk.emit_rr(OpCode::Await, d, reg[operand.0 as usize], line);
}

pub(super) fn emit_spawn(chunk: &mut Chunk, d: u8, operand: Value, reg: &[u8], line: u32) {
    chunk.emit_rr(OpCode::Spawn, d, reg[operand.0 as usize], line);
}

pub(super) fn emit_generator_frame(chunk: &mut Chunk, d: u8, line: u32) {
    chunk.emit1(OpCode::GenFrame, Chunk::pack(d, 0), line);
}

pub(super) fn emit_generator_load(
    chunk: &mut Chunk,
    d: u8,
    frame: Value,
    slot: u16,
    reg: &[u8],
    line: u32,
) {
    chunk.emit1(OpCode::GenLoad, Chunk::pack(d, reg[frame.0 as usize]), line);
    chunk.write(slot, line);
}
