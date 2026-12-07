use super::recorder::Recorder;
use super::Checker;
use vn_core::Diagnostic;
use vn_sem::bind::BindResult;
use vn_sem::scope::ScopeId;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    #[inline]
    pub(crate) fn emit(&mut self, diag: Diagnostic) {
        self.diagnostics
            .push(diag.or_file(self.source_file.clone()));
    }

    pub(crate) fn diagnostics_mark(&self) -> usize {
        self.diagnostics.len()
    }

    pub(crate) fn errors_since(&self, mark: usize) -> bool {
        self.diagnostics.all()[mark..].iter().any(|d| d.is_error())
    }

    pub(crate) fn record_scope(&mut self, rec: &mut Recorder, offset: u32) {
        rec.record_scope(offset, self.cursor.current_scope);
    }

    pub(crate) fn record_scope_span(
        &mut self,
        rec: &mut Recorder,
        start: u32,
        end: u32,
        scope: ScopeId,
    ) {
        rec.record_scope_span(start, end, scope);
    }

    pub(crate) fn with_next_child_scope<R>(
        &mut self,
        rec: &mut Recorder,
        bind: &BindResult,
        offset: u32,
        f: impl FnOnce(&mut Self, &mut Recorder) -> R,
    ) -> R {
        let saved_scope = self.cursor.current_scope;
        if let Some(child) = self.next_child_scope(bind) {
            self.cursor.current_scope = child;
            self.record_scope(rec, offset);
        }
        let res = f(self, rec);
        self.cursor.current_scope = saved_scope;
        res
    }

    pub(crate) fn with_next_child_scope_span<R>(
        &mut self,
        rec: &mut Recorder,
        bind: &BindResult,
        start: u32,
        end: u32,
        f: impl FnOnce(&mut Self, &mut Recorder) -> R,
    ) -> R {
        let saved_scope = self.cursor.current_scope;
        if let Some(child) = self.next_child_scope(bind) {
            self.cursor.current_scope = child;
            self.record_scope_span(rec, start, end, child);
        }
        let res = f(self, rec);
        self.cursor.current_scope = saved_scope;
        res
    }

    pub(crate) fn with_expected<R>(
        &mut self,
        ty: Option<Type>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let prev = self.cursor.expected_type.take();
        let prev_pending = self.cursor.expected_pending;
        let prev_owner = self.cursor.expected_owner;
        let prev_forwarded = std::mem::take(&mut self.cursor.expected_forwarded);
        self.cursor.expected_type = ty;
        self.cursor.expected_pending = ty.is_some();
        let result = f(self);
        self.cursor.expected_type = prev;
        self.cursor.expected_pending = prev_pending;
        self.cursor.expected_owner = prev_owner;
        self.cursor.expected_forwarded = prev_forwarded;
        result
    }

    pub(crate) fn in_function_body<R>(
        &mut self,
        bind: &BindResult,
        is_async: bool,
        is_generator: bool,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved_in_function = self.cursor.in_function;
        let saved_in_async = self.cursor.in_async;
        self.cursor.in_async = is_async;
        let saved_in_generator = std::mem::replace(&mut self.cursor.in_generator, is_generator);
        let saved_in_constructor = std::mem::replace(&mut self.cursor.in_constructor, false);
        let saved_loop_depth = self.cursor.loop_depth;
        let saved_switch_depth = self.cursor.switch_depth;
        let saved_narrowed = std::mem::take(&mut self.narrow.narrowed);
        let saved_aliases = std::mem::take(&mut self.narrow.aliases);
        let enclosing_subjects = self.cursor.predicate_subjects.len();
        let asserting = self.asserting(bind);
        let saved_exit = std::mem::replace(&mut self.cursor.assert_body_pending, asserting);
        if let Some((subject, ..)) = self.predicate_subject(bind) {
            self.cursor.predicate_subjects.push(subject);
        }
        self.cursor.in_function = true;
        self.cursor.loop_depth = 0;
        self.cursor.switch_depth = 0;

        let result = f(self);

        self.cursor.predicate_subjects.truncate(enclosing_subjects);
        self.cursor.assert_body_pending = saved_exit;
        self.cursor.in_function = saved_in_function;
        self.cursor.in_async = saved_in_async;
        self.cursor.in_generator = saved_in_generator;
        self.cursor.in_constructor = saved_in_constructor;
        self.cursor.loop_depth = saved_loop_depth;
        self.cursor.switch_depth = saved_switch_depth;
        self.narrow.narrowed = saved_narrowed;
        self.narrow.aliases = saved_aliases;
        self.mark_infer_env_dirty();
        result
    }

    pub(crate) fn next_child_scope(&mut self, bind: &BindResult) -> Option<ScopeId> {
        let children = &bind.scopes.get(self.cursor.current_scope).children;
        let idx = self
            .narrow
            .child_indices
            .entry(self.cursor.current_scope)
            .or_insert(0);
        if *idx < children.len() {
            let child_id = children[*idx];
            *idx += 1;
            Some(child_id)
        } else {
            None
        }
    }
}

impl Checker<'_> {
    pub(crate) fn infer_expecting(
        &mut self,
        rec: &mut Recorder,
        expr: vn_core::ast::ExprId,
        expected: Type,
        bind: &vn_sem::bind::BindResult,
    ) -> Type {
        let prev = self.cursor.expected_type.take();
        let prev_pending = self.cursor.expected_pending;
        let prev_owner = self.cursor.expected_owner;
        let prev_forwarded = std::mem::take(&mut self.cursor.expected_forwarded);
        self.cursor.expected_type = Some(expected);
        self.cursor.expected_pending = false;
        self.cursor.expected_owner = Some(expr.index());
        self.cursor.expected_forwarded = self.forwarded_operands(expr);
        let result = self.infer_type_internal(rec, expr, bind);
        self.infer.infer_cache.insert(
            (expr, self.cursor.current_scope, self.infer.infer_env_rev),
            result,
        );
        self.cursor.expected_type = prev;
        self.cursor.expected_pending = prev_pending;
        self.cursor.expected_owner = prev_owner;
        self.cursor.expected_forwarded = prev_forwarded;
        result
    }
}
