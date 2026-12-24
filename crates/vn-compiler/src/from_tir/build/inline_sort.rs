use super::context::Builder;
use super::context::Result;
use crate::ssa::ir::{BlockId, SsaVar, Terminator, Value};
use vn_core::op_id::KnownOp;
use vn_tir::{BackendTy, TirArg, TirExpr};
use vn_types::ssa::{SsaBinOp, SsaOp};

const SLOT_SPAN: u32 = 1024;
const INSERTION_RUN: i64 = 8;

struct SortVars {
    width: SsaVar,
    lo: SsaVar,
    left: SsaVar,
    right: SsaVar,
    out: SsaVar,
    src: SsaVar,
    dst: SsaVar,
    flipped: SsaVar,
    copy: SsaVar,
    next: SsaVar,
    hole: SsaVar,
}

struct Comparator<'t> {
    closure: super::context::KnownClosure,
    params: &'t [BackendTy],
}

impl<'m> Builder<'m> {
    pub(super) fn try_inline_array_sort(
        &mut self,
        recv: &TirExpr,
        source: Value,
        op_id: u64,
        args: &[TirArg],
    ) -> Result<Option<Value>> {
        let copies = op_id == KnownOp::ArrayToSorted.id();
        if !(copies || op_id == KnownOp::ArraySort.id()) || !self.inlining.is_empty() {
            return Ok(None);
        }
        let BackendTy::Array(element_id) = recv.ty else {
            return Ok(None);
        };
        if !self.tir.types.contains(element_id) {
            return Ok(None);
        }
        let [TirArg::Expr(callee)] = args else {
            return Ok(None);
        };
        let Some(comparator) = self.callback_closure(callee) else {
            return Ok(None);
        };
        let tir = self.tir;
        let Some(tf) = tir.function(comparator.func) else {
            return Ok(None);
        };
        if tf.return_ty != BackendTy::INT || !self.closure_inlinable(comparator.func, 2) {
            return Ok(None);
        }
        let element = self.tir.types.get(element_id);
        let comparator = Comparator {
            closure: comparator,
            params: &tf.params,
        };

        self.inline_serial += 1;
        let base = self.inline_serial * SLOT_SPAN;
        let vars = SortVars {
            width: SsaVar::Local(base),
            lo: SsaVar::Local(base + 1),
            left: SsaVar::Local(base + 2),
            right: SsaVar::Local(base + 3),
            out: SsaVar::Local(base + 4),
            src: SsaVar::Local(base + 5),
            dst: SsaVar::Local(base + 6),
            flipped: SsaVar::Local(base + 7),
            copy: SsaVar::Local(base + 8),
            next: SsaVar::Local(base + 9),
            hole: SsaVar::Local(base + 10),
        };
        for var in [
            vars.width, vars.lo, vars.left, vars.right, vars.out, vars.copy, vars.next, vars.hole,
        ] {
            self.var_ty.insert(var, BackendTy::INT);
        }
        self.var_ty.insert(vars.flipped, BackendTy::Bool);

        let length = self.emit(SsaOp::ArrayLength { operand: source }, BackendTy::INT);
        let array = if copies {
            self.whole_slice(source, length, recv.ty)
        } else {
            source
        };
        self.insertion_runs(&vars, array, length, element, &comparator)?;
        let run = self.int_value(INSERTION_RUN);
        let enough = self.compare(SsaBinOp::IntGt, length, run);
        let work = self.new_block();
        let done = self.new_block();
        self.branch(enough, work, done);
        self.seal_block(work);
        self.current = work;

        let scratch = self.whole_slice(array, length, recv.ty);
        self.store_var(vars.src, array);
        self.store_var(vars.dst, scratch);
        self.store_var(vars.width, run);
        let no = self.emit(SsaOp::ConstBool(false), BackendTy::Bool);
        self.store_var(vars.flipped, no);

        let pass_head = self.loop_head();
        let width = self.load_var(vars.width, BackendTy::INT)?;
        let more_passes = self.compare(SsaBinOp::IntLt, width, length);
        let pass_body = self.new_block();
        let passes_done = self.new_block();
        self.branch(more_passes, pass_body, passes_done);
        self.seal_block(pass_body);
        self.current = pass_body;

        let zero = self.int_value(0);
        self.store_var(vars.lo, zero);
        let run_head = self.loop_head();
        let lo = self.load_var(vars.lo, BackendTy::INT)?;
        let more_runs = self.compare(SsaBinOp::IntLt, lo, length);
        let run_body = self.new_block();
        let runs_done = self.new_block();
        self.branch(more_runs, run_body, runs_done);
        self.seal_block(run_body);
        self.current = run_body;

        let width = self.load_var(vars.width, BackendTy::INT)?;
        let lo = self.load_var(vars.lo, BackendTy::INT)?;
        let mid_raw = self.int_binary(SsaBinOp::IntAdd, lo, width);
        let mid = self.clamp_to(mid_raw, length, &vars)?;
        let doubled = self.int_binary(SsaBinOp::IntAdd, mid_raw, width);
        let hi = self.clamp_to(doubled, length, &vars)?;
        self.store_var(vars.left, lo);
        self.store_var(vars.right, mid);
        self.store_var(vars.out, lo);

        let merge_head = self.loop_head();
        let out = self.load_var(vars.out, BackendTy::INT)?;
        let more_items = self.compare(SsaBinOp::IntLt, out, hi);
        let item_body = self.new_block();
        let run_done = self.new_block();
        self.branch(more_items, item_body, run_done);
        self.seal_block(item_body);
        self.current = item_body;

        let take_left = self.new_block();
        let take_right = self.new_block();
        let right_exists = self.new_block();
        let both = self.new_block();
        let right = self.load_var(vars.right, BackendTy::INT)?;
        let has_right = self.compare(SsaBinOp::IntLt, right, hi);
        self.branch(has_right, right_exists, take_left);
        self.seal_block(right_exists);
        self.current = right_exists;
        let left = self.load_var(vars.left, BackendTy::INT)?;
        let has_left = self.compare(SsaBinOp::IntLt, left, mid);
        self.branch(has_left, both, take_right);
        self.seal_block(both);
        self.current = both;

        let src = self.load_var(vars.src, recv.ty)?;
        let left = self.load_var(vars.left, BackendTy::INT)?;
        let right = self.load_var(vars.right, BackendTy::INT)?;
        let a = self.emit(
            SsaOp::ArrayGetIndex {
                object: src,
                index: left,
            },
            element,
        );
        let b = self.emit(
            SsaOp::ArrayGetIndex {
                object: src,
                index: right,
            },
            element,
        );
        let right_first = self.goes_after(&comparator, a, b)?;
        self.branch(right_first, take_right, take_left);
        self.seal_block(take_left);
        self.seal_block(take_right);

        let next = self.new_block();
        self.current = take_left;
        self.move_item(&vars, vars.left, recv.ty, element)?;
        let from = self.current;
        self.jump(next, from);
        self.current = take_right;
        self.move_item(&vars, vars.right, recv.ty, element)?;
        let from = self.current;
        self.jump(next, from);
        self.seal_block(next);
        self.current = next;
        let out = self.load_var(vars.out, BackendTy::INT)?;
        let one = self.int_value(1);
        let advanced = self.int_binary(SsaBinOp::IntAdd, out, one);
        self.store_var(vars.out, advanced);
        let from = self.current;
        self.jump(merge_head, from);
        self.seal_block(merge_head);

        self.seal_block(run_done);
        self.current = run_done;
        self.store_var(vars.lo, hi);
        let from = self.current;
        self.jump(run_head, from);
        self.seal_block(run_head);

        self.seal_block(runs_done);
        self.current = runs_done;
        let src = self.load_var(vars.src, recv.ty)?;
        let dst = self.load_var(vars.dst, recv.ty)?;
        self.store_var(vars.src, dst);
        self.store_var(vars.dst, src);
        let flipped = self.load_var(vars.flipped, BackendTy::Bool)?;
        let toggled = self.emit(
            SsaOp::Unary {
                op: vn_types::ssa::SsaUnOp::Not,
                operand: flipped,
            },
            BackendTy::Bool,
        );
        self.store_var(vars.flipped, toggled);
        let width = self.load_var(vars.width, BackendTy::INT)?;
        let widened = self.int_binary(SsaBinOp::IntAdd, width, width);
        self.store_var(vars.width, widened);
        let from = self.current;
        self.jump(pass_head, from);
        self.seal_block(pass_head);

        self.seal_block(passes_done);
        self.current = passes_done;
        let flipped = self.load_var(vars.flipped, BackendTy::Bool)?;
        let copy_back = self.new_block();
        let finished = self.new_block();
        self.branch(flipped, copy_back, finished);
        self.seal_block(copy_back);
        self.current = copy_back;
        let zero = self.int_value(0);
        self.store_var(vars.copy, zero);
        let copy_head = self.loop_head();
        let at = self.load_var(vars.copy, BackendTy::INT)?;
        let more_copies = self.compare(SsaBinOp::IntLt, at, length);
        let copy_body = self.new_block();
        let copied = self.new_block();
        self.branch(more_copies, copy_body, copied);
        self.seal_block(copy_body);
        self.current = copy_body;
        let sorted = self.load_var(vars.src, recv.ty)?;
        let at = self.load_var(vars.copy, BackendTy::INT)?;
        let item = self.emit(
            SsaOp::ArrayGetIndex {
                object: sorted,
                index: at,
            },
            element,
        );
        self.emit_effect(SsaOp::ArraySetIndex {
            object: array,
            index: at,
            value: item,
        });
        let one = self.int_value(1);
        let advanced = self.int_binary(SsaBinOp::IntAdd, at, one);
        self.store_var(vars.copy, advanced);
        let from = self.current;
        self.jump(copy_head, from);
        self.seal_block(copy_head);
        self.seal_block(copied);
        self.current = copied;
        let from = self.current;
        self.jump(finished, from);
        self.seal_block(finished);
        self.current = finished;
        let from = self.current;
        self.jump(done, from);
        self.seal_block(done);
        self.current = done;
        Ok(Some(array))
    }

    fn whole_slice(&mut self, array: Value, length: Value, ty: BackendTy) -> Value {
        let zero = self.int_value(0);
        self.emit(
            SsaOp::CallNativeOp {
                object: array,
                args: vec![zero, length],
                op_id: KnownOp::ArraySlice.id(),
            },
            ty,
        )
    }

    fn goes_after(&mut self, comparator: &Comparator, a: Value, b: Value) -> Result<Value> {
        let args = [a, b]
            .into_iter()
            .zip(comparator.params)
            .map(|(value, param)| self.coerce(value, *param))
            .collect();
        let order = self.inline_lowered_body(
            comparator.closure.func,
            args,
            BackendTy::INT,
            None,
            Some(comparator.closure.upvalues.clone()),
        )?;
        let zero = self.int_value(0);
        Ok(self.compare(SsaBinOp::IntGt, order, zero))
    }

    fn insertion_runs(
        &mut self,
        vars: &SortVars,
        array: Value,
        length: Value,
        element: BackendTy,
        comparator: &Comparator,
    ) -> Result<()> {
        let one = self.int_value(1);
        self.store_var(vars.next, one);
        let items_head = self.loop_head();
        let next = self.load_var(vars.next, BackendTy::INT)?;
        let more_items = self.compare(SsaBinOp::IntLt, next, length);
        let item_body = self.new_block();
        let items_done = self.new_block();
        self.branch(more_items, item_body, items_done);
        self.seal_block(item_body);
        self.current = item_body;

        let run_mask = self.int_value(!(INSERTION_RUN - 1));
        let run_start = self.int_binary(SsaBinOp::IntAnd, next, run_mask);
        let item = self.emit(
            SsaOp::ArrayGetIndex {
                object: array,
                index: next,
            },
            element,
        );
        self.store_var(vars.hole, next);

        let shift_head = self.loop_head();
        let hole = self.load_var(vars.hole, BackendTy::INT)?;
        let has_previous = self.compare(SsaBinOp::IntGt, hole, run_start);
        let ask = self.new_block();
        let shift = self.new_block();
        let placed = self.new_block();
        self.branch(has_previous, ask, placed);
        self.seal_block(ask);
        self.current = ask;
        let hole = self.load_var(vars.hole, BackendTy::INT)?;
        let one = self.int_value(1);
        let before = self.int_binary(SsaBinOp::IntSub, hole, one);
        let previous = self.emit(
            SsaOp::ArrayGetIndex {
                object: array,
                index: before,
            },
            element,
        );
        let out_of_order = self.goes_after(comparator, previous, item)?;
        self.branch(out_of_order, shift, placed);
        self.seal_block(shift);
        self.seal_block(placed);
        self.current = shift;
        self.emit_effect(SsaOp::ArraySetIndex {
            object: array,
            index: hole,
            value: previous,
        });
        self.emit_effect(SsaOp::ArraySetIndex {
            object: array,
            index: before,
            value: item,
        });
        self.store_var(vars.hole, before);
        let from = self.current;
        self.jump(shift_head, from);
        self.seal_block(shift_head);

        self.current = placed;
        let next = self.load_var(vars.next, BackendTy::INT)?;
        let one = self.int_value(1);
        let advanced = self.int_binary(SsaBinOp::IntAdd, next, one);
        self.store_var(vars.next, advanced);
        let from = self.current;
        self.jump(items_head, from);
        self.seal_block(items_head);
        self.seal_block(items_done);
        self.current = items_done;
        Ok(())
    }

    fn move_item(
        &mut self,
        vars: &SortVars,
        from_var: SsaVar,
        array_ty: BackendTy,
        element: BackendTy,
    ) -> Result<()> {
        let src = self.load_var(vars.src, array_ty)?;
        let dst = self.load_var(vars.dst, array_ty)?;
        let at = self.load_var(from_var, BackendTy::INT)?;
        let item = self.emit(
            SsaOp::ArrayGetIndex {
                object: src,
                index: at,
            },
            element,
        );
        let out = self.load_var(vars.out, BackendTy::INT)?;
        self.emit_effect(SsaOp::ArraySetIndex {
            object: dst,
            index: out,
            value: item,
        });
        let one = self.int_value(1);
        let advanced = self.int_binary(SsaBinOp::IntAdd, at, one);
        self.store_var(from_var, advanced);
        Ok(())
    }

    fn clamp_to(&mut self, value: Value, limit: Value, vars: &SortVars) -> Result<Value> {
        let slot = vars.copy;
        self.store_var(slot, value);
        let over = self.compare(SsaBinOp::IntGt, value, limit);
        let clamp = self.new_block();
        let keep = self.new_block();
        let joined = self.new_block();
        self.branch(over, clamp, keep);
        self.seal_block(clamp);
        self.seal_block(keep);
        self.current = clamp;
        self.store_var(slot, limit);
        let from = self.current;
        self.jump(joined, from);
        self.current = keep;
        let from = self.current;
        self.jump(joined, from);
        self.seal_block(joined);
        self.current = joined;
        self.load_var(slot, BackendTy::INT)
    }

    fn loop_head(&mut self) -> BlockId {
        let head = self.new_block();
        let from = self.current;
        self.set_term(Terminator::Jump {
            target: head,
            args: Vec::new(),
        });
        self.add_pred(head, from);
        self.current = head;
        head
    }

    fn int_value(&mut self, value: i64) -> Value {
        self.emit(SsaOp::ConstInt(value), BackendTy::INT)
    }

    fn int_binary(&mut self, op: SsaBinOp, lhs: Value, rhs: Value) -> Value {
        self.emit(SsaOp::Binary { op, lhs, rhs }, BackendTy::INT)
    }

    fn compare(&mut self, op: SsaBinOp, lhs: Value, rhs: Value) -> Value {
        self.emit(SsaOp::Binary { op, lhs, rhs }, BackendTy::Bool)
    }
}
