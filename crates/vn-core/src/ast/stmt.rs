use super::arena::{ExprId, StmtId};
use super::decl::Decl;
use super::expr::AstId;
use super::operators::VarKind;
use super::pattern::Pattern;
use super::types::TypeNode;
use crate::source::SourceRange;

#[derive(Clone, Debug)]
pub struct VarDeclarator {
    pub id: Pattern,
    pub type_ann: Option<TypeNode>,
    pub init: Option<ExprId>,
    pub range: SourceRange,
}

#[derive(Clone, Debug)]
pub struct VariableDecl {
    pub kind: VarKind,
    pub ast_id: AstId,
    pub declarators: Vec<VarDeclarator>,
    pub is_declare: bool,
    pub range: SourceRange,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Block {
        stmts: Vec<StmtId>,
    },
    Empty,
    Expr {
        expression: ExprId,
    },
    Decl(Box<Decl>),

    Error,

    If {
        test: ExprId,
        consequent: StmtId,
        alternate: Option<StmtId>,
    },
    While {
        test: ExprId,
        body: StmtId,
    },
    DoWhile {
        body: StmtId,
        test: ExprId,
    },
    For {
        init: Option<Box<ForInit>>,
        test: Option<ExprId>,
        update: Option<ExprId>,
        body: StmtId,
    },
    ForOf {
        kind: VarKind,
        left: Pattern,
        right: ExprId,
        body: StmtId,
        is_await: bool,
    },

    Return {
        argument: Option<ExprId>,
    },
    Break,
    Continue,
    Throw {
        argument: ExprId,
    },
    Try {
        block: StmtId,
        catches: Vec<CatchClause>,
        finally: Option<StmtId>,
    },
    Using {
        declarations: Vec<VarDeclarator>,
        is_await: bool,
    },
}

#[derive(Clone, Debug)]
pub enum ForInit {
    Var {
        kind: VarKind,
        declarators: Vec<VarDeclarator>,
    },
    Expr(ExprId),
}

#[derive(Clone, Debug)]
pub struct CatchClause {
    pub param: Option<Pattern>,
    pub type_ann: Option<TypeNode>,
    pub body: StmtId,
    pub range: SourceRange,
}
