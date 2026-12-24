pub const STEP_CODE_SHIFT: u32 = 3;
pub const STEP_WIDTH_MASK: i64 = (1 << STEP_CODE_SHIFT) - 1;
pub const STEP_END: i64 = 0;

pub fn step_at(text: &str, offset: usize) -> i64 {
    text.get(offset..)
        .and_then(|rest| rest.chars().next())
        .map_or(STEP_END, |c| {
            i64::from(u32::from(c)) << STEP_CODE_SHIFT | c.len_utf8() as i64
        })
}
