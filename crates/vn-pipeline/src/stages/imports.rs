use vn_core::ast::*;
use vn_core::{AtomInterner, SourceRange};

pub struct ImportSite {
    pub specifier: String,
    pub range: SourceRange,
}

pub fn collect_imports(
    program: &Program,
    ast_arena: &AstArena,
    interner: &AtomInterner,
) -> Vec<ImportSite> {
    let mut collector = ImportCollector::new(ast_arena, interner);
    collector.visit_program(program);
    collector.imports
}

struct ImportCollector<'a> {
    imports: Vec<ImportSite>,
    ast_arena: &'a AstArena,
    interner: &'a AtomInterner,
}

impl<'a> ImportCollector<'a> {
    fn new(ast_arena: &'a AstArena, interner: &'a AtomInterner) -> Self {
        Self {
            imports: Vec::new(),
            ast_arena,
            interner,
        }
    }

    fn visit_program(&mut self, program: &Program) {
        for &stmt in &program.body {
            self.visit_stmt(stmt);
        }
    }

    fn visit_stmt(&mut self, stmt: StmtId) {
        let node = self.ast_arena.stmt(stmt);
        if let StmtKind::Decl(decl) = &node.kind {
            self.visit_decl(decl, node.range)
        }
    }

    fn record(&mut self, source: vn_core::Atom, range: SourceRange) {
        let specifier = self.interner.resolve(source);
        if self.imports.iter().all(|site| site.specifier != specifier) {
            self.imports.push(ImportSite {
                specifier: specifier.to_owned(),
                range,
            });
        }
    }

    fn visit_decl(&mut self, decl: &Decl, range: SourceRange) {
        match decl {
            Decl::Import(import) => self.record(import.source, range),
            Decl::Export(export) => match export {
                ExportDecl::Named {
                    source: Some(src), ..
                } => self.record(*src, range),
                ExportDecl::Named { .. } => {}
                ExportDecl::All { source, .. } => self.record(*source, range),
                ExportDecl::Decl { .. } => {}
            },
            Decl::Namespace(ns) => {
                for decl in &ns.body {
                    self.visit_decl(decl, range);
                }
            }
            Decl::Variable(_)
            | Decl::Function(_)
            | Decl::Class(_)
            | Decl::Interface(_)
            | Decl::TypeAlias(_)
            | Decl::Enum(_)
            | Decl::Extension(_) => {}
        }
    }
}
