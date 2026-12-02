use vn_core::OpCode;

#[inline(always)]
pub fn next_word(code: &[u16], ip: &mut usize) -> u16 {
    debug_assert!(*ip < code.len());
    let word = unsafe { *code.get_unchecked(*ip) };
    *ip += 1;
    word
}

#[inline(always)]
pub fn peek_word(code: &[u16], ip: usize) -> u16 {
    debug_assert!(ip < code.len());
    unsafe { *code.get_unchecked(ip) }
}

#[inline(always)]
pub fn peek_word_at(code: &[u16], ip: usize, offset: usize) -> u16 {
    debug_assert!(ip + offset < code.len());
    unsafe { *code.get_unchecked(ip + offset) }
}

#[inline(always)]
pub fn next_offset(code: &[u16], ip: &mut usize) -> usize {
    let hi = next_word(code, ip) as u32;
    let lo = next_word(code, ip) as u32;
    ((hi << 16) | lo) as usize
}

#[inline(always)]
pub fn decode_op(raw: u16) -> OpCode {
    match OpCode::from_u8(raw as u8) {
        Some(op) => op,
        None => unreachable!(),
    }
}

#[inline(always)]
pub fn const_at(constants: &[crate::value::VmValue], idx: usize) -> crate::value::VmValue {
    debug_assert!(idx < constants.len());
    unsafe { *constants.get_unchecked(idx) }
}
