use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::value::VmValue;

mod cell;
mod errors;
mod lazy;

pub use cell::TaskCell;
pub(crate) use cell::{
    alloc_handle, alloc_lazy, gather_one, outcome_of_cell, settle, track_cell, Status,
};
pub(crate) use errors::{derives_from_error, error_value};
pub use lazy::LazyTask;
pub(crate) use lazy::TaskArgs;

pub(crate) type Outcome = Result<VmValue, VmValue>;
pub(crate) type Inbox = Rc<RefCell<VecDeque<u64>>>;

pub(crate) fn lazy_started_twice() -> &'static str {
    lazy::STARTED_TWICE
}
