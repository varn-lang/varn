use crate::ops_control_calls::exec_control_calls_op;
use crate::ops_literals_vars::exec_literals_vars_op;
use crate::ops_math_cmp::exec_math_cmp_op;
use crate::ops_misc::exec_misc_op;
use crate::ops_native::exec_native_op;
use crate::ops_objects_collections::exec_objects_collections_op;
use crate::reg_ops::class_ops::exec_class_op;
use crate::reg_ops::class_ops::{exec_make_enum_variant_reg, exec_new_variant_reg};
use crate::reg_ops::enum_ops::exec_invoke_runtime_static_reg;
use crate::reg_ops::enum_ops::exec_module_op_reg;
use opgroups::*;
use vn_core::OpCode;
use vn_vm::error::VmOutcome;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;
pub(crate) mod debug;
pub(crate) mod modules;
pub(crate) mod opgroups;
pub(crate) mod ops_build;
pub(crate) mod ops_control_calls;
pub(crate) mod ops_literals_vars;
pub(crate) mod ops_math_cmp;
pub(crate) mod ops_misc;
pub(crate) mod ops_native;
pub(crate) mod ops_objects_collections;
pub(crate) mod reg_ops;

#[inline(always)]
fn hi(w: u16) -> usize {
    (w >> 8) as usize
}

#[inline(always)]
fn lo(w: u16) -> usize {
    (w & 0xFF) as usize
}

pub struct OpcodeDriver;

pub static OPCODE_DRIVER: OpcodeDriver = OpcodeDriver;

impl vn_vm::exec::driver::FrameDriver for OpcodeDriver {
    fn run_frames(&self, ctx: &mut ExecCtx, depth: usize) -> VmOutcome {
        run_until_inner(ctx, depth)
    }
}

#[inline(never)]
fn run_until_inner(ctx: &mut ExecCtx, depth: usize) -> VmOutcome {
    'frame_loop: while ctx.frames.len() > depth {
        let frame_idx = ctx.frames.len() - 1;

        let closure_rc = ctx.frames[frame_idx].clone_closure();
        let closure = &closure_rc;

        match vn_vm::exec::driver::frame_entry::enter(ctx, closure, frame_idx, depth) {
            vn_vm::exec::driver::frame_entry::Entry::Interpret => {}
            vn_vm::exec::driver::frame_entry::Entry::NextFrame => continue 'frame_loop,
            vn_vm::exec::driver::frame_entry::Entry::Done(result) => return result,
        }

        let base = ctx.frames[frame_idx].base;
        let mut ip = ctx.frames[frame_idx].ip;
        let debugging = ctx.debug.is_some();

        macro_rules! tryv {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(err) => {
                        ctx.frames[frame_idx].ip = ip;
                        match vn_vm::exec::exceptions::handle_runtime_error(ctx, err, depth) {
                            Ok(()) => continue 'frame_loop,
                            Err(err) => return Err(err).into(),
                        }
                    }
                }
            };
        }

        // Every chunk that reaches the interpreter passed
        // `vn_types::bytecode::verify_chunk` when the compiler finished it:
        // all words decode, jumps land on instruction boundaries, and
        // register and constant operands are in range. `ip` only advances
        // by decoded lengths or verified jumps, so every read below is in
        // bounds and every opcode word is valid.
        loop {
            if debugging {
                crate::debug::check_break(ctx, closure, frame_idx, ip);
            }

            let code = &closure.proto.chunk.code;
            let raw_op = vn_vm::exec::fetch::peek_word(code, ip);
            ip += 1;
            let first_reg = (raw_op >> 8) as usize;

            let op = vn_vm::exec::fetch::decode_op(raw_op);

            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);

            #[cfg(feature = "profiling")]
            if let Some(counts) = ctx.profile.opcode_counts.as_ref() {
                counts[(raw_op as u8) as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }

            macro_rules! reg_box {
                ($r:expr) => {
                    ctx.stack.box_reg(base, $r)
                };
            }

            match op {
                OpCode::LoadGlobalIdx => {
                    let gidx = closure.module_base as usize
                        + vn_vm::exec::fetch::peek_word(code, ip) as usize;
                    ip += 1;

                    let nv = ctx.globals_ref().get_by_index_unchecked(gidx);
                    tryv!(ctx.stack.unbox_into_reg(base, first_reg, nv));
                    ctx.record_hotspot_global(gidx);
                }
                OpCode::LoadNativeGlobalIdx => {
                    let gidx = vn_vm::exec::fetch::peek_word(code, ip) as usize;
                    ip += 1;

                    let nv = ctx.globals_ref().get_by_index_unchecked(gidx);
                    tryv!(ctx.stack.unbox_into_reg(base, first_reg, nv));
                    ctx.record_hotspot_global(gidx);
                }
                OpCode::LoadConst => {
                    let cidx = vn_vm::exec::fetch::peek_word(code, ip) as usize;
                    ip += 1;

                    debug_assert!(
                        cidx < closure.constants.len(),
                        "const index OOB: {cidx} >= {}",
                        closure.constants.len()
                    );
                    let nv = vn_vm::exec::fetch::const_at(&closure.constants, cidx);
                    tryv!(ctx.stack.unbox_into_reg(base, first_reg, nv));
                }
                OpCode::LoadNull => {
                    tryv!(ctx
                        .stack
                        .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::null()));
                }
                OpCode::DefineGlobalIdx | OpCode::StoreGlobalIdx => {
                    let src = hi(vn_vm::exec::fetch::peek_word(code, ip));
                    let gidx = closure.module_base as usize
                        + vn_vm::exec::fetch::peek_word_at(code, ip, 1) as usize;
                    ip += 2;
                    let val = reg_box!(src);
                    ctx.globals_mut().set_by_index_unchecked(gidx, val);
                }
                OpCode::LoadInt => {
                    let val = vn_vm::exec::fetch::peek_word(code, ip) as i16;
                    ip += 1;
                    tryv!(ctx.stack.unbox_into_reg(
                        base,
                        first_reg,
                        vn_vm::value::VmValue::from_int(val as i64),
                    ));
                }
                OpCode::Move => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    ip += 1;
                    tryv!(ctx.stack.mov(base, first_reg, hi(w1)));
                }
                OpCode::BinU64 => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    let operator = vn_vm::exec::fetch::peek_word_at(code, ip, 1);
                    ip += 2;
                    let a = ctx.stack.box_reg(base, hi(w1));
                    let b = ctx.stack.box_reg(base, lo(w1));
                    let r = match vn_core::BinOp::from_index(operator) {
                        Some(op) => vn_vm::exec::arith::u64_binary(op, a, b)
                            .map_err(vn_vm::error::RuntimeError::from),
                        None => Err(vn_vm::error::RuntimeError::new("u64: bad operator")),
                    };
                    let r = tryv!(r);
                    tryv!(ctx.stack.unbox_into_reg(base, first_reg, r));
                }
                OpCode::Convert => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    ip += 1;
                    let v = ctx.stack.box_reg(base, hi(w1));
                    let r = match vn_core::ValueConv::from_u8(lo(w1) as u8) {
                        Some(conv) => vn_vm::exec::convert::convert(conv, v, &mut ctx.heap),
                        None => Err(vn_vm::error::RuntimeError::new("convert: bad operand")),
                    };
                    let r = tryv!(r);
                    tryv!(ctx.stack.unbox_into_reg(base, first_reg, r));
                }
                literals_vars_ops!() => {
                    let handled = tryv!(exec_literals_vars_op(
                        ctx, op, code, &mut ip, base, frame_idx, closure, first_reg,
                    ));
                    debug_assert!(handled, "exec_literals_vars_op must handle grouped opcodes");
                }

                math_cmp_ops!() => {
                    let handled = tryv!(exec_math_cmp_op(
                        ctx, op, code, &mut ip, base, frame_idx, closure, first_reg,
                    ));
                    debug_assert!(handled, "exec_math_cmp_op must handle grouped opcodes");
                }

                control_call_ops!() => {
                    if let Some(flow) = tryv!(exec_control_calls_op(
                        ctx, op, code, &mut ip, base, frame_idx, closure, first_reg, depth,
                    )) {
                        match flow {
                            crate::ops_control_calls::ControlCallFlow::ContinueInstruction => {}
                            crate::ops_control_calls::ControlCallFlow::ContinueFrame => {
                                continue 'frame_loop;
                            }
                            crate::ops_control_calls::ControlCallFlow::Return(v) => {
                                return Ok(v).into();
                            }
                        }
                    }
                }

                object_ops!() => {
                    if let Some(flow) = tryv!(exec_objects_collections_op(
                        ctx, op, code, &mut ip, base, frame_idx, closure, first_reg,
                    )) {
                        match flow {
                            crate::ops_objects_collections::ObjectFlow::ContinueInstruction => {}
                            crate::ops_objects_collections::ObjectFlow::ContinueFrame => {
                                continue 'frame_loop;
                            }
                        }
                    }
                }

                class_ops!() => {
                    ctx.frames[frame_idx].ip = ip;
                    tryv!(exec_class_op(
                        ctx, op, code, &mut ip, base, frame_idx, closure, first_reg,
                    ));
                    let frame_idx2 = ctx.frames.len() - 1;
                    ip = ctx.frames[frame_idx2].ip;
                }
                OpCode::NewVariant => {
                    ctx.frames[frame_idx].ip = ip;
                    tryv!(exec_new_variant_reg(ctx, code, &mut ip, base));
                }
                OpCode::MakeEnumVariant => {
                    ctx.frames[frame_idx].ip = ip;
                    tryv!(exec_make_enum_variant_reg(
                        ctx, code, &mut ip, base, frame_idx, closure,
                    ));
                    let frame_idx2 = ctx.frames.len() - 1;
                    ip = ctx.frames[frame_idx2].ip;
                }

                OpCode::Throw => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    let src = hi(w1);
                    let val = reg_box!(src);
                    ctx.frames[frame_idx].ip = ip;
                    match vn_vm::exec::exceptions::raise(ctx, val, depth) {
                        Ok(()) => continue 'frame_loop,
                        Err(err) => return Err(err).into(),
                    }
                }

                OpCode::GenFrame => {
                    let dest = hi(vn_vm::exec::fetch::peek_word(code, ip));
                    ip += 1;
                    let slots = ctx.jit.generator_frame as i64;
                    tryv!(ctx
                        .stack
                        .unbox_into_reg(base, dest, VmValue::from_int(slots)));
                }
                OpCode::GenLoad => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    let slot = vn_vm::exec::fetch::peek_word(code, ip + 1);
                    ip += 2;
                    let slots = reg_box!(lo(w1)).as_int();
                    let value = unsafe { vn_vm::generator_slot_read(slots, slot) };
                    tryv!(ctx.stack.unbox_into_reg(base, hi(w1), value));
                }
                OpCode::GenStore => {
                    let w1 = vn_vm::exec::fetch::peek_word(code, ip);
                    let slot = vn_vm::exec::fetch::peek_word(code, ip + 1);
                    ip += 2;
                    let slots = reg_box!(hi(w1)).as_int();
                    let value = reg_box!(lo(w1));
                    unsafe { vn_vm::generator_slot_write(slots, slot, value) };
                }
                OpCode::GenSave => ctx.save_generator_homes(),
                OpCode::GenRestore => tryv!(ctx.restore_generator_homes()),
                OpCode::Await => {
                    let src = hi(vn_vm::exec::fetch::peek_word(code, ip));
                    ip += 1;
                    let fut = reg_box!(src);
                    ctx.frames[frame_idx].ip = ip;
                    match tryv!(ctx.begin_await(fut, first_reg as u16)) {
                        vn_vm::exec::ctx_tasks::AwaitStep::Ready(v) => {
                            tryv!(ctx.stack.unbox_into_reg(base, first_reg, v));
                        }
                        vn_vm::exec::ctx_tasks::AwaitStep::Thrown(val) => {
                            match vn_vm::exec::exceptions::raise(ctx, val, depth) {
                                Ok(()) => continue 'frame_loop,
                                Err(err) => return Err(err).into(),
                            }
                        }
                        vn_vm::exec::ctx_tasks::AwaitStep::Entered => continue 'frame_loop,
                        vn_vm::exec::ctx_tasks::AwaitStep::Pending(cell) => {
                            ctx.vm_suspend = Some(vn_vm::exec::VmSuspend::Await {
                                cell,
                                dest_reg: first_reg as u16,
                            });
                            return Ok(VmValue::null()).into();
                        }
                    }
                }

                OpCode::LoadModule | OpCode::LoadModuleSlot | OpCode::StoreModuleSlot => {
                    ctx.frames[frame_idx].ip = ip;
                    tryv!(exec_module_op_reg(
                        ctx, op, code, &mut ip, frame_idx, closure, first_reg,
                    ));
                    ip = ctx.frames[frame_idx].ip;
                }

                OpCode::InvokeRuntimeStatic => {
                    ctx.frames[frame_idx].ip = ip;
                    tryv!(exec_invoke_runtime_static_reg(
                        ctx, code, &mut ip, base, frame_idx, closure,
                    ));
                    let frame_idx2 = ctx.frames.len() - 1;
                    ip = ctx.frames[frame_idx2].ip;
                }
                OpCode::Intrinsic
                | OpCode::IntrinsicDirect
                | OpCode::CallNativeOp
                | OpCode::CallNativeOpSpread => {
                    tryv!(exec_native_op(
                        ctx, op, code, &mut ip, frame_idx, first_reg, closure
                    ));
                }

                OpCode::Try
                | OpCode::PopTry
                | OpCode::GetEnumTag
                | OpCode::GetEnumName
                | OpCode::Spawn
                | OpCode::LoadStaticFn => {
                    tryv!(exec_misc_op(
                        ctx, op, code, &mut ip, base, first_reg, closure
                    ));
                }
                OpCode::Nop => {}
            }

            if ctx.vm_suspend.is_some() {
                ctx.frames[frame_idx].ip = ip;
                return Ok(VmValue::null()).into();
            }
        }
    }
    Ok(VmValue::null()).into()
}
