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
pub(crate) use cell::{alloc_handle, alloc_lazy, outcome_of_cell, settle, Cancel, Status};
pub(crate) use errors::{derives_from_error, error_value};
pub(crate) use gather::{child_ended, Tie};
pub use lazy::LazyTask;
pub(crate) use lazy::TaskArgs;

pub(crate) type Outcome = Result<VmValue, VmValue>;
pub(crate) type Inbox = Rc<RefCell<VecDeque<u64>>>;

pub(crate) fn lazy_started_twice() -> &'static str {
    lazy::STARTED_TWICE
}
