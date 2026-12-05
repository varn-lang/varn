use super::param_types::compatible_param_type;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{Arg, ExprId};
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionParam, Type};

impl<'r> Checker<'r> {
    pub(in super::super) fn check_call_args_with_context(
        &mut self,
        rec: &mut Recorder,
        args: &[Arg],
        params: &[FunctionParam],
        bind: &BindResult,
    ) {
        for (i, arg) in args.iter().enumerate() {
            let param = if i < params.len() {
                Some(&params[i])
            } else if params.last().is_some_and(|p| p.is_rest) {
                params.last()
            } else {
                None
            };

            match arg {
                Arg::Positional(e) => {
                    let expected = param.map(|p| compatible_param_type(p, &self.ty_table));
                    self.check_argument(rec, *e, expected, bind);
                }
                Arg::Spread(e) => {
                    let expected = param.filter(|p| p.is_rest).map(|p| Type::resolved(p.ty));
                    self.check_argument(rec, *e, expected, bind);
                }
                Arg::Named { label, value } => {
                    let expected = params
                        .iter()
                        .find(|p| p.name.as_deref() == Some(label.as_str()))
                        .map(|p| Type::resolved(p.ty));
                    self.check_argument(rec, *value, expected, bind);
                }
            }
        }
    }

    fn check_argument(
        &mut self,
        rec: &mut Recorder,
        value: ExprId,
        expected: Option<Type>,
        bind: &BindResult,
    ) {
        self.with_expected(expected, |c| c.check_expr(rec, value, bind));
        let given = self.infer_type(rec, value, bind);
        self.reject_void_value(&given, self.ast_arena.expr(value).range);
    }
}
