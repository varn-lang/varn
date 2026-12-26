use super::context::{Builder, Captures, Result};
use crate::ssa::ir::{BlockId, SsaVar, Terminator, Value};
use std::sync::Arc;
use vn_tir::inlinable::{node_count, CallSite, NODE_BUDGET};
use vn_tir::{BackendTy, ClassId, DynReason, FnId, TirArg, TirClassDef};
use vn_types::ssa::{SsaBinOp, SsaOp};

const MAX_TARGETS: usize = 4;
const MAX_DEPTH: usize = 2;

#[derive(Clone, Copy)]
pub(super) enum Dispatch {
    Slot(u16),
    Selector(u32),
    Function(BackendTy),
}

struct Receivers {
    roots: Vec<ClassId>,
    interface: Option<Arc<str>>,
    only_classes: bool,
    sealed: bool,
}

pub(super) struct DispatchPlan<'a> {
    dispatch: Dispatch,
    targets: Targets,
    args: &'a [TirArg],
}

struct Targets {
    known: Vec<Target>,
    coverage: Coverage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coverage {
    Partial,
    Module,
    Whole,
}

struct Target {
    func: FnId,
    classes: Vec<Arc<str>>,
}

impl<'m> Builder<'m> {
    pub(super) fn dispatch_plan<'a>(
        &self,
        dispatch: Dispatch,
        receiver: BackendTy,
        name: &str,
        args: &'a [TirArg],
        site: CallSite,
    ) -> Option<DispatchPlan<'a>> {
        if self.mode == crate::from_tir::CompileMode::Debuggable
            || self.inlining.len() >= MAX_DEPTH
            || !args.iter().all(|arg| matches!(arg, TirArg::Expr(_)))
        {
            return None;
        }
        let targets = match dispatch {
            Dispatch::Slot(_) | Dispatch::Selector(_) => {
                self.dispatch_targets(&self.receivers(receiver)?, name, args, site)?
            }
            Dispatch::Function(callee) => self.function_targets(callee, args, site)?,
        };
        Some(DispatchPlan {
            dispatch,
            targets,
            args,
        })
    }

    pub(super) fn inline_dispatch(
        &mut self,
        plan: DispatchPlan<'_>,
        receiver: Value,
        ty: BackendTy,
        awaited: Option<BackendTy>,
    ) -> Result<Value> {
        let DispatchPlan {
            dispatch,
            targets,
            args,
        } = plan;
        let argv = match dispatch {
            Dispatch::Slot(_) | Dispatch::Function(_) => self.lower_args(args)?,
            Dispatch::Selector(_) => {
                let mut argv = Vec::with_capacity(args.len());
                for arg in args {
                    let value = self.lower_inlined_arg(arg.value())?;
                    argv.push(self.tagged(value, arg.value().ty));
                }
                argv
            }
        };
        self.inline_serial += 1;
        let result = SsaVar::Local(self.inline_serial * super::inline_body::LOCAL_SPAN);
        let join = self.new_block();
        let found = match dispatch {
            Dispatch::Slot(_) | Dispatch::Selector(_) => SsaOp::InstanceClass { operand: receiver },
            Dispatch::Function(_) => SsaOp::ClosureFunction { operand: receiver },
        };
        let found = self.emit(found, BackendTy::INT);

        let Targets {
            mut known,
            coverage,
        } = targets;
        let last = if coverage == Coverage::Whole {
            known.pop()
        } else {
            None
        };

        for target in known {
            let hit = self.new_block();
            match dispatch {
                Dispatch::Slot(_) | Dispatch::Selector(_) => {
                    for class in &target.classes {
                        let class = self.emit(
                            self.global_load(class),
                            BackendTy::Dynamic(DynReason::Runtime),
                        );
                        let wanted =
                            self.emit(SsaOp::ClassIdentity { operand: class }, BackendTy::INT);
                        self.enter_if_same(found, wanted, hit);
                    }
                }
                Dispatch::Function(_) => {
                    let wanted = self.int_value(i64::from(target.func.0));
                    self.enter_if_same(found, wanted, hit);
                }
            }
            let miss = self.current;
            self.seal_block(hit);
            self.current = hit;
            let value = self.inline_target(target.func, &argv, args, receiver, ty)?;
            self.join_with(join, result, value);
            self.current = miss;
        }

        let value = match last {
            Some(target) => self.inline_target(target.func, &argv, args, receiver, ty)?,
            None => {
                self.block_mut(self.current).cold = coverage == Coverage::Module;
                self.dispatch_at_runtime(dispatch, receiver, args, argv, ty, awaited)
            }
        };
        self.join_with(join, result, value);

        self.seal_block(join);
        self.current = join;
        let value = self.read_var(result, join)?;
        Ok(self.coerce(value, ty))
    }

    fn dispatch_at_runtime(
        &mut self,
        dispatch: Dispatch,
        receiver: Value,
        args: &[TirArg],
        mut argv: Vec<Value>,
        ty: BackendTy,
        awaited: Option<BackendTy>,
    ) -> Value {
        let answer_ty = awaited.unwrap_or(ty);
        let answered = match dispatch {
            Dispatch::Function(callee) => {
                let shape = self.declared_call_shape(callee, args, &mut argv);
                self.emit(
                    SsaOp::Call {
                        callee: receiver,
                        args: argv,
                        shape,
                    },
                    answer_ty,
                )
            }
            Dispatch::Slot(slot) => self.emit(
                SsaOp::InvokeSlot {
                    recv: receiver,
                    slot,
                    args: argv,
                },
                answer_ty,
            ),
            Dispatch::Selector(selector) => self.emit(
                SsaOp::InterfaceInvoke {
                    recv: receiver,
                    selector,
                    args: argv,
                },
                answer_ty,
            ),
        };
        match awaited {
            Some(_) => self.emit(SsaOp::Await { operand: answered }, ty),
            None => answered,
        }
    }

    fn enter_if_same(&mut self, found: Value, wanted: Value, hit: BlockId) {
        let cond = self.emit(
            SsaOp::Binary {
                op: SsaBinOp::IntEq,
                lhs: found,
                rhs: wanted,
            },
            BackendTy::Bool,
        );
        let miss = self.new_block();
        let from = self.current;
        self.set_term(Terminator::Branch {
            cond,
            then_blk: hit,
            then_args: vec![],
            else_blk: miss,
            else_args: vec![],
        });
        self.add_pred(hit, from);
        self.add_pred(miss, from);
        self.seal_block(miss);
        self.current = miss;
    }

    fn inline_target(
        &mut self,
        func: FnId,
        argv: &[Value],
        args: &[TirArg],
        receiver: Value,
        ty: BackendTy,
    ) -> Result<Value> {
        let tir = self.tir;
        let body = tir.function(func).ok_or(crate::OptError::Unsupported(
            "from_tir: dispatch target is missing",
        ))?;
        let (this, captures) = match body.this_class.filter(|_| body.has_this) {
            Some(owner) => {
                let this = self.emit(SsaOp::Cast { operand: receiver }, BackendTy::class(owner));
                (Some(this), None)
            }
            None => (None, Some(Captures::HeldBy(receiver))),
        };
        let given = argv
            .iter()
            .zip(args)
            .zip(&body.params)
            .map(|((value, arg), param)| self.widen_for(*value, arg.value().ty, *param))
            .collect();
        let returned = body.body_return_ty(&tir.types);
        let value = self.inline_lowered_body(func, given, returned, this, captures)?;
        if !self.is_open() {
            return Ok(value);
        }
        let value = self.widen_for(value, returned, ty);
        Ok(self.coerce(value, ty))
    }

    fn join_with(&mut self, join: BlockId, result: SsaVar, value: Value) {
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

    fn dispatch_targets(
        &self,
        receivers: &Receivers,
        name: &str,
        args: &[TirArg],
        site: CallSite,
    ) -> Option<Targets> {
        let mut targets: Vec<Target> = Vec::new();
        let mut classes = 0;
        let mut sealed = receivers.sealed;
        let mut covered = receivers.only_classes;
        for def in &self.tir.class_defs {
            if def.enum_id.is_some() || !self.receives(receivers, def) {
                continue;
            }
            sealed &= !self.is_exported_class(def);
            if def.is_abstract {
                continue;
            }
            classes += 1;
            if classes > MAX_TARGETS {
                return None;
            }
            let func = self.method_of_instances(def, name).filter(|&func| {
                self.gslot(&def.name).is_some()
                    && self.self_fn != Some(func)
                    && !self.inlining.iter().any(|frame| frame.func == func)
                    && self.method_inlinable(func, args, site)
            });
            let Some(func) = func else {
                covered = false;
                continue;
            };
            match targets.iter_mut().find(|target| target.func == func) {
                Some(target) => target.classes.push(def.name.clone()),
                None => targets.push(Target {
                    func,
                    classes: vec![def.name.clone()],
                }),
            }
        }
        let coverage = match (covered, sealed) {
            (true, true) => Coverage::Whole,
            (true, false) => Coverage::Module,
            (false, _) => Coverage::Partial,
        };
        self.within_budget(targets, coverage)
    }

    fn function_targets(
        &self,
        callee: BackendTy,
        args: &[TirArg],
        site: CallSite,
    ) -> Option<Targets> {
        let BackendTy::Fn(sig) = callee.non_nullable(&self.tir.types) else {
            return None;
        };
        let candidates = self.function_values?.of_signature(sig);
        if candidates.len() > MAX_TARGETS {
            return None;
        }
        let known: Vec<Target> = candidates
            .iter()
            .filter(|&&func| self.function_inlinable(func, args, site))
            .map(|&func| Target {
                func,
                classes: Vec::new(),
            })
            .collect();
        let coverage = if known.len() == candidates.len() {
            Coverage::Module
        } else {
            Coverage::Partial
        };
        self.within_budget(known, coverage)
    }

    fn within_budget(&self, known: Vec<Target>, coverage: Coverage) -> Option<Targets> {
        let nodes: usize = known
            .iter()
            .filter_map(|target| self.tir.function(target.func))
            .map(node_count)
            .sum();
        (!known.is_empty() && nodes <= NODE_BUDGET).then_some(Targets { known, coverage })
    }

    fn receivers(&self, ty: BackendTy) -> Option<Receivers> {
        let ty = ty.non_nullable(&self.tir.types);
        if let BackendTy::Class(class, _) = ty {
            return Some(Receivers {
                roots: vec![class],
                interface: None,
                only_classes: self.class_def(class).is_some(),
                sealed: true,
            });
        }
        if let BackendTy::Dynamic(DynReason::Interface(shape)) = ty {
            let key = self.tir.types.shape_interface(shape)?.clone();
            let declared_here =
                vn_core::interface_key::module_of(&key) == Some(self.tir.source_file.as_ref());
            return Some(Receivers {
                roots: Vec::new(),
                only_classes: !self.tir.enums.iter().any(|e| e.implements.contains(&key)),
                sealed: declared_here && self.tir.exports.is_empty(),
                interface: Some(key),
            });
        }
        if let BackendTy::Dynamic(DynReason::Union(union)) = ty {
            let members = self.tir.types.get_union(union);
            let roots: Vec<ClassId> = members
                .iter()
                .filter_map(|member| member.class_id())
                .collect();
            return Some(Receivers {
                only_classes: roots.len() == members.len()
                    && roots.iter().all(|&root| self.class_def(root).is_some()),
                roots,
                interface: None,
                sealed: true,
            });
        }
        None
    }

    fn receives(&self, receivers: &Receivers, def: &TirClassDef) -> bool {
        let is_root =
            |class: ClassId| def.class_id == Some(class) || self.descends_from(def, class);
        receivers.roots.iter().any(|&root| is_root(root))
            || receivers
                .interface
                .as_ref()
                .is_some_and(|key| self.implements(def, key))
    }

    fn implements(&self, def: &TirClassDef, key: &Arc<str>) -> bool {
        let mut class = def.class_id;
        while let Some(info) = class.and_then(|id| self.tir.class(id)) {
            if info.layout.implements.contains(key) {
                return true;
            }
            class = info.parent;
        }
        false
    }

    fn method_of_instances(&self, def: &TirClassDef, name: &str) -> Option<FnId> {
        let mut owner = def;
        loop {
            if !owner.decorators.is_empty() {
                return None;
            }
            if let Some(member) = owner.instance_member(name) {
                return member.decorators.is_empty().then_some(member.func);
            }
            owner = self.class_def(owner.parent?)?;
        }
    }
}
