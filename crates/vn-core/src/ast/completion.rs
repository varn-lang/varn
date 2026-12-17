use super::{AstArena, StmtId, StmtKind};

pub fn can_complete_normally(stmt: StmtId, arena: &AstArena) -> bool {
    match &arena.stmt(stmt).kind {
        StmtKind::Return { .. } | StmtKind::Throw { .. } | StmtKind::Break | StmtKind::Continue => {
            false
        }
        StmtKind::Block { stmts } => stmts.iter().all(|&s| can_complete_normally(s, arena)),
        StmtKind::If {
            consequent,
            alternate: Some(alternate),
            ..
        } => can_complete_normally(*consequent, arena) || can_complete_normally(*alternate, arena),
        StmtKind::Try {
            block,
            catches,
            finally,
        } => {
            let body = can_complete_normally(*block, arena)
                || catches.iter().any(|c| can_complete_normally(c.body, arena));
            body && finally.is_none_or(|f| can_complete_normally(f, arena))
        }
        StmtKind::If {
            alternate: None, ..
        }
        | StmtKind::Empty
        | StmtKind::Expr { .. }
        | StmtKind::Decl(_)
        | StmtKind::Error
        | StmtKind::While { .. }
        | StmtKind::DoWhile { .. }
        | StmtKind::For { .. }
        | StmtKind::ForOf { .. }
        | StmtKind::Using { .. } => true,
    }
}
