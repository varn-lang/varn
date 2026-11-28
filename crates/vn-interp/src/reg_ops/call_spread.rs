use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

pub(crate) fn exec_call_spread_reg(
    cx: &mut ExecCtx,
    callee: VmValue,
    base: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
) -> VmResult<bool> {
    let mut expanded = Vec::new();
    let window: Vec<VmValue> = (0..arg_count)
        .map(|i| cx.stack.box_reg(base, arg_start + i))
        .collect();
    vn_vm::exec::calls::expand_spread_args(&mut cx.heap, window, &mut expanded);
    let flat_count = expanded.len();
    cx.stage.clear();
    cx.stage.push(callee);
    for nv in expanded {
        cx.stage.push(nv);
    }
    let prepared = cx.prepare_call(callee, flat_count)?;
    cx.dispatch_prepared_call(prepared)?;

    if cx.frames.len() > frame_idx + 1 {
        cx.frames.last_mut().unwrap().return_reg = dest as u16;
        return Ok(true);
    }

    let result = cx.stage_pop();
    cx.store_call_result(frame_idx, dest, result)?;
    Ok(false)
}
