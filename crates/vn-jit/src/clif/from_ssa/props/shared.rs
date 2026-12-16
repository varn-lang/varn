use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::Ctx;

#[derive(Clone, Copy)]
pub(crate) enum MemberSite<'a> {
    Named(&'a str),
    Selector(u32),
}

impl MemberSite<'_> {
    pub(crate) fn key(self, ctx: &Ctx<'_>) -> Result<i64, String> {
        match self {
            MemberSite::Named(name) => Ok(str_idx(ctx, name)? as i64),
            MemberSite::Selector(selector) => Ok(i64::from(selector)),
        }
    }
}

pub(crate) fn emit_this(ctx: &Ctx<'_>) -> Result<Value, String> {
    ctx.this
        .ok_or_else(|| "from_ssa: `this` in a frameless body".into())
}

pub(crate) fn only_when_cached(b: &mut FunctionBuilder, cs: u16, hit_path: Value) -> Value {
    if cs == u16::from(vn_types::chunk::Chunk::NO_IC_SLOT) {
        b.ins().iconst(types::I8, 0)
    } else {
        hit_path
    }
}

pub(crate) fn str_idx(ctx: &Ctx<'_>, s: &str) -> Result<usize, String> {
    ctx.proto
        .chunk
        .constants
        .iter()
        .position(|e| {
            matches!(e, vn_types::PoolEntry::Literal(vn_types::Literal::Str(t)) if t.as_ref() == s)
        })
        .ok_or_else(|| format!("from_ssa: string {s:?} not in pool"))
}
