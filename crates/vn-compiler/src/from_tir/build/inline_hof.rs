use super::context::{Builder, KnownClosure, Result};
use crate::ssa::ir::{BlockId, SsaVar, Terminator, Value};
use crate::OptError;
use vn_core::op_id::KnownOp;
use vn_tir::{BackendTy, Resolution, TirArg, TirExpr, TirExprKind};
use vn_types::ssa::{SsaBinOp, SsaOp};

const SLOT_SPAN: u32 = 1024;

struct HofLoop {
    index: SsaVar,
    head: BlockId,
    exit: BlockId,
}

enum Shape {
    Collect,
    Select,
    Visit,
    Fold,
    All,
    Any,
    First,
    FirstIndex,
}

impl Shape {
    fn of(op: KnownOp) -> Option<Shape> {
        match op {
            KnownOp::ArrayMap => Some(Shape::Collect),
            KnownOp::ArrayFilter => Some(Shape::Select),
            KnownOp::ArrayForEach => Some(Shape::Visit),
            KnownOp::ArrayReduce => Some(Shape::Fold),
            KnownOp::ArrayEvery => Some(Shape::All),
            KnownOp::ArraySome => Some(Shape::Any),
            KnownOp::ArrayFind => Some(Shape::First),
            KnownOp::ArrayFindIndex => Some(Shape::FirstIndex),
            KnownOp::ArrayPush
            | KnownOp::IntToString
            | KnownOp::StrStartsWith
            | KnownOp::StrEndsWith
            | KnownOp::StrSlice
            | KnownOp::StrIndexOf
            | KnownOp::StrIncludes
            | KnownOp::StrSplit
            | KnownOp::StrSubstring
            | KnownOp::StrCharCodeAt
            | KnownOp::StrCodePointAt
            | KnownOp::GeneratorNext
            | KnownOp::ArrayNew
            | KnownOp::MapNew
            | KnownOp::SetNew
            | KnownOp::ArrayReserve
            | KnownOp::ArraySort
            | KnownOp::ArraySlice => None,
        }
    }

    fn callback_arity(&self) -> usize {
        match self {
            Shape::Fold => 4,
            Shape::Collect
            | Shape::Select
            | Shape::Visit
            | Shape::All
            | Shape::Any
            | Shape::First
            | Shape::FirstIndex => 3,
        }
    }
}

impl<'m> Builder<'m> {
    pub(super) fn try_inline_array_hof(
        &mut self,
        recv: &TirExpr,
        array: Value,
        op_id: u64,
        args: &[TirArg],
        ty: BackendTy,
    ) -> Result<Option<Value>> {
        let Some(shape) = KnownOp::of_id(op_id).and_then(Shape::of) else {
            return Ok(None);
        };
        if !self.inlining.is_empty() {
            return Ok(None);
        }
        let BackendTy::Array(element_id) = recv.ty else {
            return Ok(None);
        };
        if !self.tir.types.contains(element_id) {
            return Ok(None);
        }
        let expected_args = if matches!(shape, Shape::Fold) { 2 } else { 1 };
        let mut exprs = Vec::with_capacity(args.len());
        for arg in args {
            match arg {
                TirArg::Expr(e) => exprs.push(e),
                TirArg::Named { .. } | TirArg::Spread(_) => return Ok(None),
            }
        }
        if exprs.len() != expected_args {
            return Ok(None);
        }
        let Some(callback) = self.callback_closure(exprs[0]) else {
            return Ok(None);
        };
        let tir = self.tir;
        let Some(tf) = tir.function(callback.func) else {
            return Ok(None);
        };
        let declared = tf.params.len();
        if declared > shape.callback_arity()
            || !self.closure_inlinable(callback.func, declared)
            || !self.callback_returns_expected(&shape, tf.return_ty)
        {
            return Ok(None);
        }
        let element = self.tir.types.get(element_id);
        self.inline_serial += 1;
        let base = self.inline_serial * SLOT_SPAN;
        let index = SsaVar::Local(base);
        let result = SsaVar::Local(base + 1);

        let seed = match shape {
            Shape::Fold => {
                let initial = self.lower_expr(exprs[1])?;
                Some(self.coerce(initial, ty))
            }
            Shape::All => Some(self.emit(SsaOp::ConstBool(true), BackendTy::Bool)),
            Shape::Any => Some(self.emit(SsaOp::ConstBool(false), BackendTy::Bool)),
            Shape::First | Shape::FirstIndex => Some(self.emit(SsaOp::ConstNull, ty)),
            Shape::Collect | Shape::Select | Shape::Visit => None,
        };
        if let Some(seed) = seed {
            self.var_ty.insert(result, self.value_ty(seed));
            self.store_var(result, seed);
        }
        let collected = match shape {
            Shape::Collect | Shape::Select => {
                let storage = self.array_storage(ty, &[]);
                let out = self.emit(
                    SsaOp::BuildArray {
                        elements: Vec::new(),
                        storage,
                    },
                    ty,
                );
                if matches!(shape, Shape::Collect) {
                    let count = self.emit(SsaOp::ArrayLength { operand: array }, BackendTy::INT);
                    self.emit(
                        SsaOp::CallNativeOp {
                            object: out,
                            args: vec![count],
                            op_id: KnownOp::ArrayReserve.id(),
                        },
                        BackendTy::Void,
                    );
                }
                Some(out)
            }
            Shape::Visit
            | Shape::Fold
            | Shape::All
            | Shape::Any
            | Shape::First
            | Shape::FirstIndex => None,
        };

        let hof = self.begin_hof_loop(array, index);
        let at = self.load_var(index, BackendTy::INT)?;
        let item = self.emit(
            SsaOp::ArrayGetIndex {
                object: array,
                index: at,
            },
            element,
        );
        let mut call_args = Vec::with_capacity(4);
        if matches!(shape, Shape::Fold) {
            call_args.push(self.load_var(result, ty)?);
        }
        call_args.extend([item, at, array]);
        call_args.truncate(declared);
        let call_args: Vec<Value> = call_args
            .into_iter()
            .zip(&tf.params)
            .map(|(value, param)| self.coerce(value, *param))
            .collect();
        let call_ty = tf.return_ty;
        let returned = self.inline_lowered_body(
            callback.func,
            call_args,
            call_ty,
            None,
            Some(callback.upvalues),
        )?;

        match shape {
            Shape::Collect => {
                let slot = self.array_slot_ty(ty);
                let value = self.coerce(returned, slot);
                self.emit_effect(SsaOp::ArrayPush {
                    array: collected.ok_or_else(missing_array)?,
                    value,
                });
                self.finish_iteration(&hof)?;
            }
            Shape::Select => {
                let keep = self.coerce(returned, BackendTy::Bool);
                let push = self.new_block();
                let next = self.new_block();
                self.branch(keep, push, next);
                self.seal_block(push);
                self.current = push;
                self.emit_effect(SsaOp::ArrayPush {
                    array: collected.ok_or_else(missing_array)?,
                    value: item,
                });
                let from = self.current;
                self.jump(next, from);
                self.seal_block(next);
                self.current = next;
                self.finish_iteration(&hof)?;
            }
            Shape::Visit => self.finish_iteration(&hof)?,
            Shape::Fold => {
                let next = self.coerce(returned, ty);
                self.store_var(result, next);
                self.finish_iteration(&hof)?;
            }
            Shape::All | Shape::Any | Shape::First | Shape::FirstIndex => {
                let decided = self.coerce(returned, BackendTy::Bool);
                let stop = self.new_block();
                let next = self.new_block();
                let (hit, miss) = match shape {
                    Shape::All => (next, stop),
                    Shape::Any
                    | Shape::First
                    | Shape::FirstIndex
                    | Shape::Collect
                    | Shape::Select
                    | Shape::Visit
                    | Shape::Fold => (stop, next),
                };
                self.branch(decided, hit, miss);
                self.seal_block(stop);
                self.seal_block(next);
                self.current = stop;
                let found = match shape {
                    Shape::All => self.emit(SsaOp::ConstBool(false), BackendTy::Bool),
                    Shape::Any => self.emit(SsaOp::ConstBool(true), BackendTy::Bool),
                    Shape::First => self.coerce(item, ty),
                    Shape::FirstIndex => self.coerce(at, ty),
                    Shape::Collect | Shape::Select | Shape::Visit | Shape::Fold => {
                        return Err(OptError::Unsupported("from_tir: hof stop value"))
                    }
                };
                self.store_var(result, found);
                let from = self.current;
                self.jump(hof.exit, from);
                self.current = next;
                self.finish_iteration(&hof)?;
            }
        }

        self.seal_block(hof.head);
        self.seal_block(hof.exit);
        self.current = hof.exit;
        let value = match shape {
            Shape::Collect | Shape::Select => collected.ok_or_else(missing_array)?,
            Shape::Visit => self.emit(SsaOp::ConstNull, ty),
            Shape::Fold | Shape::All | Shape::Any | Shape::First | Shape::FirstIndex => {
                self.load_var(result, ty)?
            }
        };
        Ok(Some(value))
    }

    pub(super) fn callback_closure(&self, callee: &TirExpr) -> Option<KnownClosure> {
        match (&callee.kind, &callee.res) {
            (TirExprKind::Closure { func, upvalues }, _) => Some(KnownClosure {
                func: *func,
                upvalues: upvalues.clone(),
            }),
            (TirExprKind::Var, Resolution::Local(id)) => {
                self.known_closures.get(&self.local_var(id.0)).cloned()
            }
            _ => None,
        }
    }

    fn callback_returns_expected(&self, shape: &Shape, returned: BackendTy) -> bool {
        match shape {
            Shape::Select | Shape::All | Shape::Any | Shape::First | Shape::FirstIndex => {
                returned == BackendTy::Bool
            }
            Shape::Collect | Shape::Visit | Shape::Fold => true,
        }
    }

    fn array_slot_ty(&self, array_ty: BackendTy) -> BackendTy {
        match array_ty {
            BackendTy::Array(id) if self.tir.types.contains(id) => self.tir.types.get(id),
            BackendTy::Array(_)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(_)
            | BackendTy::Record(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => BackendTy::Dynamic(vn_tir::DynReason::Boxed),
        }
    }

    fn begin_hof_loop(&mut self, array: Value, index: SsaVar) -> HofLoop {
        let length = self.emit(SsaOp::ArrayLength { operand: array }, BackendTy::INT);
        let zero = self.emit(SsaOp::ConstInt(0), BackendTy::INT);
        self.var_ty.insert(index, BackendTy::INT);
        self.store_var(index, zero);
        let head = self.new_block();
        let body = self.new_block();
        let exit = self.new_block();
        let from = self.current;
        self.jump(head, from);
        self.current = head;
        let at = self.read_var(index, head).expect("loop index is defined");
        let more = self.emit(
            SsaOp::Binary {
                op: SsaBinOp::IntLt,
                lhs: at,
                rhs: length,
            },
            BackendTy::Bool,
        );
        self.branch(more, body, exit);
        self.seal_block(body);
        self.current = body;
        HofLoop { index, head, exit }
    }

    fn finish_iteration(&mut self, hof: &HofLoop) -> Result<()> {
        let at = self.load_var(hof.index, BackendTy::INT)?;
        let one = self.emit(SsaOp::ConstInt(1), BackendTy::INT);
        let next = self.emit(
            SsaOp::Binary {
                op: SsaBinOp::IntAdd,
                lhs: at,
                rhs: one,
            },
            BackendTy::INT,
        );
        self.store_var(hof.index, next);
        let from = self.current;
        self.jump(hof.head, from);
        Ok(())
    }

    pub(super) fn jump(&mut self, target: BlockId, from: BlockId) {
        self.set_term(Terminator::Jump {
            target,
            args: Vec::new(),
        });
        self.add_pred(target, from);
    }

    pub(super) fn branch(&mut self, cond: Value, then_blk: BlockId, else_blk: BlockId) {
        let from = self.current;
        self.set_term(Terminator::Branch {
            cond,
            then_blk,
            then_args: Vec::new(),
            else_blk,
            else_args: Vec::new(),
        });
        self.add_pred(then_blk, from);
        self.add_pred(else_blk, from);
    }
}

fn missing_array() -> OptError {
    OptError::Unsupported("from_tir: hof result array is missing")
}
