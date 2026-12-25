use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::value::VmValue;

mod cancel;
mod cell;
mod errors;
mod gather;
mod lazy;

pub(crate) use cancel::{cancel, cancelled_error, interrupt, stop_asked};
pub use cell::TaskCell;
pub(crate) use cell::{alloc_handle, alloc_lazy, settle, Cancel, Status};
pub(crate) use errors::{derives_from_error, error_value};
pub(crate) use gather::{child_ended, next_child, Tie};
pub(crate) use lazy::STARTED_TWICE;
pub(crate) use lazy::{Claim, TaskArgs};
pub use lazy::{LazyTask, TaskStart};

pub(crate) type Outcome = Result<VmValue, VmValue>;
pub(crate) type Inbox = Rc<RefCell<VecDeque<u64>>>;

pub(crate) fn lazy_started_twice(ctx: &mut crate::exec::ExecCtx) -> VmValue {
    let error = crate::error::RuntimeError::new(STARTED_TWICE);
    crate::exec::exceptions::thrown_value_for(&error, ctx)
}
