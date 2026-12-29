use super::stmts::collect_stmt;
use vn_core::ast::{AstArena, AstId, ExprId, Program};

#[derive(Clone, Copy, Debug)]
pub struct SpatialEntry {
    pub start: u32,
    pub end: u32,
    pub expr: ExprId,
}

#[derive(Clone, Debug, Default)]
pub struct SpatialIndex {
    entries: Vec<SpatialEntry>,
}

impl SpatialIndex {
    pub fn build(program: &Program, a: &AstArena) -> Self {
        let initial_cap = program.body.len().saturating_mul(4).clamp(16, 512);
        let mut entries = Vec::with_capacity(initial_cap);
        for stmt in &program.body {
            collect_stmt(a, stmt, &mut entries);
        }
        entries.shrink_to_fit();

        entries.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| (b.end.saturating_sub(b.start)).cmp(&a.end.saturating_sub(a.start)))
        });
        Self { entries }
    }

    pub fn innermost_starting_at(&self, start: u32) -> Option<AstId> {
        let first = self.entries.partition_point(|entry| entry.start < start);
        self.entries[first..]
            .iter()
            .take_while(|entry| entry.start == start)
            .min_by_key(|entry| entry.end.saturating_sub(entry.start))
            .map(|entry| entry.expr.index())
    }

    pub fn innermost_ending_at(&self, end: u32) -> Option<AstId> {
        self.entries
            .iter()
            .filter(|entry| entry.end == end)
            .min_by_key(|entry| entry.end.saturating_sub(entry.start))
            .map(|entry| entry.expr.index())
    }

    pub fn exprs(&self) -> impl Iterator<Item = ExprId> + '_ {
        self.entries.iter().map(|e| e.expr)
    }
}
