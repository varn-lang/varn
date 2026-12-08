use vn_core::ast::Decl;
use vn_core::{Diagnostic, ErrorCode, SourceRange};
use vn_modules::layer::Layer;

impl super::Binder<'_> {
    pub(super) fn require_native_contract(&mut self, decl: &Decl) {
        let Some(range) = declared_without_body(decl) else {
            return;
        };
        match self.resolver.library().layer_of_file(&self.source_file) {
            Layer::Core | Layer::Runtime => {}
            Layer::Std | Layer::User => self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidStatement,
                    "`declare` promises an implementation the host provides: only a native contract can write it",
                )
                .with_range(range),
            ),
        }
    }
}

fn declared_without_body(decl: &Decl) -> Option<SourceRange> {
    match decl {
        Decl::Variable(v) => v.is_declare.then_some(v.range),
        Decl::Function(f) => f.modifiers.is_declare.then_some(f.range),
        Decl::Class(c) => c.modifiers.is_declare.then_some(c.range),
        Decl::Enum(e) => e.is_declare.then_some(e.range),
        Decl::Namespace(n) => n.is_declare.then_some(n.range),
        Decl::Interface(_)
        | Decl::TypeAlias(_)
        | Decl::Import(_)
        | Decl::Export(_)
        | Decl::Extension(_) => None,
    }
}
