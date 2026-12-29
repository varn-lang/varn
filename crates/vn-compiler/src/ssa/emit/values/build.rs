use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_core::OpCode;
use vn_types::chunk::Chunk;

pub(super) fn emit_build_array(
    chunk: &mut Chunk,
    d: u8,
    elements: &[Value],
    storage: vn_core::ArrayStorage,
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    for (i, e) in elements.iter().enumerate() {
        chunk.emit_rr(OpCode::Move, call_base + i as u8, reg[e.0 as usize], line);
    }
    chunk.emit(OpCode::BuildArray, line);
    chunk.write(Chunk::pack(d, call_base), line);
    chunk.write(Chunk::pack(elements.len() as u8, storage.bits()), line);
}

pub(super) fn emit_build_tuple(
    chunk: &mut Chunk,
    d: u8,
    elements: &[Value],
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    for (i, e) in elements.iter().enumerate() {
        chunk.emit_rr(OpCode::Move, call_base + i as u8, reg[e.0 as usize], line);
    }
    chunk.emit(OpCode::BuildTuple, line);
    chunk.write(Chunk::pack(d, call_base), line);
    chunk.write(Chunk::pack(elements.len() as u8, 0), line);
}

pub(super) fn emit_new_variant(
    chunk: &mut Chunk,
    d: u8,
    template: Value,
    payload: &[Value],
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    for (i, e) in payload.iter().enumerate() {
        chunk.emit_rr(OpCode::Move, call_base + i as u8, reg[e.0 as usize], line);
    }
    chunk.emit(OpCode::NewVariant, line);
    chunk.write(Chunk::pack(d, call_base), line);
    chunk.write(
        Chunk::pack(payload.len() as u8, reg[template.0 as usize]),
        line,
    );
}

pub(super) fn emit_build_object(
    chunk: &mut Chunk,
    d: u8,
    pairs: &[(Arc<str>, Value)],
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    let count = pairs.len();
    let mut is_contiguous = count > 0;
    let mut start_reg = call_base;
    if count > 0 {
        let first = reg[pairs[0].1 .0 as usize];
        for (i, (_, v)) in pairs.iter().enumerate() {
            if reg[v.0 as usize] != first + i as u8 {
                is_contiguous = false;
                break;
            }
        }
        if is_contiguous {
            start_reg = first;
        } else {
            for (i, (_, v)) in pairs.iter().enumerate() {
                chunk.emit_rr(OpCode::Move, call_base + i as u8, reg[v.0 as usize], line);
            }
        }
    }
    let keys = pairs.iter().map(|(k, _)| Arc::from(k.as_ref())).collect();
    let shape_idx = chunk.add_shape(keys);
    chunk.emit(OpCode::BuildObjectWithShape, line);
    chunk.write(Chunk::pack(d, start_reg), line);
    chunk.write(shape_idx, line);
}

pub(super) fn emit_build_map(
    chunk: &mut Chunk,
    d: u8,
    pairs: &[(Value, Value)],
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    for (i, (k, v)) in pairs.iter().enumerate() {
        chunk.emit_rr(
            OpCode::Move,
            call_base + (i * 2) as u8,
            reg[k.0 as usize],
            line,
        );
        chunk.emit_rr(
            OpCode::Move,
            call_base + (i * 2 + 1) as u8,
            reg[v.0 as usize],
            line,
        );
    }
    chunk.emit(OpCode::BuildMap, line);
    chunk.write(Chunk::pack(d, call_base), line);
    chunk.write(Chunk::pack(pairs.len() as u8, 0), line);
}

pub(super) fn emit_build_str(chunk: &mut Chunk, d: u8, parts: &[Value], reg: &[u8], line: u32) {
    chunk.write(Chunk::pack_op(OpCode::BuildStr, d), line);
    chunk.write(Chunk::pack(parts.len() as u8, 0), line);
    for p in parts {
        chunk.write(Chunk::pack(reg[p.0 as usize], 0), line);
    }
}

pub(super) fn emit_build_array_spread(
    chunk: &mut Chunk,
    d: u8,
    elements: &[vn_types::ssa::SsaSpread<Value>],
    storage: vn_core::ArrayStorage,
    reg: &[u8],
    call_base: u8,
    line: u32,
) {
    chunk.emit(OpCode::BuildArray, line);
    chunk.write(Chunk::pack(d, call_base), line);
    chunk.write(Chunk::pack(0, storage.bits()), line);
    for element in elements {
        let op = if element.spread {
            OpCode::ArrayExtend
        } else {
            OpCode::ArrayPush
        };
        chunk.emit_rr(op, d, reg[element.value.0 as usize], line);
    }
}
