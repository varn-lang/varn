use super::context::{Builder, Result};
use crate::ssa::ir::{SsaVar, Terminator, Value};
use std::sync::Arc;
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, DynReason, FnId, TirArg, TirExpr};
use vn_types::ssa::SsaOp;

const MAX_IMPLEMENTORS: usize = 4;

pub(super) struct InterfacePlan<'a> {
    implementors: Vec<Implementor>,
    args: Vec<&'a TirExpr>,
}

struct Implementor {
    class: vn_tir::ClassId,
    name: Arc<str>,
    func: FnId,
}

impl<'m> Builder<'m> {
    pub(super) fn interface_plan<'a>(
        &self,
        name: &str,
        args: &'a [TirArg],
        site: CallSite,
    ) -> Option<InterfacePlan<'a>> {
        if self.mode == crate::from_tir::CompileMode::Debuggable || self.inlining.len() >= 4 {
            return None;
        }
        let exprs: Option<Vec<_>> = args
            .iter()
            .map(|a| match a {
                TirArg::Expr(e) => Some(e),
                TirArg::Named { .. } | TirArg::Spread(_) => None,
            })
            .collect();
        Some(InterfacePlan {
            args: exprs?,
            implementors: self.implementors(name, args, site)?,
        })
    }

    pub(super) fn inline_interface_call(
        &mut self,
        plan: InterfacePlan<'_>,
        receiver: Value,
        selector: u32,
        ty: BackendTy,
        awaited: Option<BackendTy>,
    ) -> Result<Value> {
        let InterfacePlan { implementors, args } = plan;
        let mut argv = Vec::with_capacity(args.len());
        for expr in args {
            argv.push(self.lower_inlined_arg(expr)?);
        }
        self.inline_serial += 1;
        let result = SsaVar::Local(self.inline_serial * super::inline_body::LOCAL_SPAN);
        let join = self.new_block();

        for implementor in implementors {
            let class = self.emit(
                self.global_load(&implementor.name),
                BackendTy::Dynamic(DynReason::Runtime),
            );
            let is_instance = self.emit(
                SsaOp::TypeTest {
                    value: receiver,
                    class,
                    guard: true,
                },
                BackendTy::Bool,
            );
            let hit = self.new_block();
            let miss = self.new_block();
            let from = self.current;
            self.set_term(Terminator::Branch {
                cond: is_instance,
                then_blk: hit,
                then_args: vec![],
                else_blk: miss,
                else_args: vec![],
            });
            self.add_pred(hit, from);
            self.add_pred(miss, from);
            self.seal_block(hit);
            self.seal_block(miss);

            self.current = hit;
            let this = self.emit(
                SsaOp::Cast { operand: receiver },
                BackendTy::class(implementor.class),
            );
            let value =
                self.inline_lowered_body(implementor.func, argv.clone(), ty, Some(this), None)?;
            self.join_with(join, result, value);
            self.current = miss;
        }

        let answered = self.emit(
            SsaOp::InterfaceInvoke {
                recv: receiver,
                selector,
                args: argv,
            },
            awaited.unwrap_or(ty),
        );
        let value = match awaited {
            Some(_) => self.emit(SsaOp::Await { operand: answered }, ty),
            None => answered,
        };
        self.join_with(join, result, value);

        self.seal_block(join);
        self.current = join;
        let value = self.read_var(result, join)?;
        Ok(self.coerce(value, ty))
    }

    fn join_with(&mut self, join: vn_types::ssa::BlockId, result: SsaVar, value: Value) {
        if !self.is_open() {
            return;
        }
        self.store_var(result, value);
        let from = self.current;
        self.set_term(Terminator::Jump {
            target: join,
            args: vec![],
        });
        self.add_pred(join, from);
    }

    fn implementors(
        &self,
        name: &str,
        args: &[TirArg],
        site: CallSite,
    ) -> Option<Vec<Implementor>> {
        let mut found = Vec::new();
        for def in &self.tir.class_defs {
            let declares = def
                .methods
                .iter()
                .any(|m| !m.is_static && m.key.as_ref() == name);
            let (Some(class), true) = (def.class_id, declares) else {
                continue;
            };
            let func = self.devirtualized_method(class, name)?;
            if self.inlining.iter().any(|frame| frame.func == func)
                || !self.method_inlinable(func, args, site)
                || self.gslot(&def.name).is_none()
            {
                return None;
            }
            found.push(Implementor {
                class,
                name: def.name.clone(),
                func,
            });
        }
        (1..=MAX_IMPLEMENTORS)
            .contains(&found.len())
            .then_some(found)
    }
}
