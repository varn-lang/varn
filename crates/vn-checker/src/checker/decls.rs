use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::Decl;
use vn_sem::bind::BindResult;

impl<'r> Checker<'r> {
    pub(crate) fn check_decls(&mut self, rec: &mut Recorder, decls: &[Decl], bind: &BindResult) {
        for decl in decls {
            self.check_decl(rec, decl, bind);
        }
    }

    pub(crate) fn check_decl(&mut self, rec: &mut Recorder, decl: &Decl, bind: &BindResult) {
        match decl {
            Decl::Variable(v) => self.check_variable(rec, v, decl.range(), bind),

            Decl::Function(f) => self.check_function_decl(rec, f, bind),

            Decl::Class(c) => self.check_class(rec, c, bind),

            Decl::Enum(e) => self.check_enum(rec, e, bind),

            Decl::Interface(interface) => {
                self.check_interface_this(&interface.body);
                self.check_builtin_contracts(&interface.extends, bind);
                if let Some(scope) = self.next_child_scope(bind) {
                    let (start, end) = (interface.range.start.offset, interface.range.end.offset);
                    self.record_scope_span(rec, start, end, scope);
                }
            }

            Decl::Extension(ext) => self.check_extension(rec, ext, bind),

            Decl::Namespace(ns) => {
                let saved_scope = self.cursor.current_scope;
                if let Some(ns_scope) = self.next_child_scope(bind) {
                    self.cursor.current_scope = ns_scope;
                    self.record_scope(rec, ns.range.start.offset);
                    self.record_scope_span(
                        rec,
                        ns.range.start.offset,
                        ns.range.end.offset,
                        ns_scope,
                    );
                }
                self.check_decls(rec, &ns.body, bind);
                self.cursor.current_scope = saved_scope;
            }

            Decl::Export(e) => {
                self.check_export(rec, e, bind);
            }

            Decl::TypeAlias(alias) => self.check_type_alias(rec, alias, bind),

            Decl::Import(_) => {}
        }
    }
}
