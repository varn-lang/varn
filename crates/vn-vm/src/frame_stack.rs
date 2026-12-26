use crate::frame::CallFrame;
use crate::profile::ProfileCounters;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct FrameStack {
    frames: Vec<CallFrame>,

    pending_ip: usize,

    task_floor: usize,

    counters: Option<Arc<ProfileCounters>>,
}

impl FrameStack {
    pub(crate) fn frames_field_offset() -> usize {
        std::mem::offset_of!(FrameStack, frames)
    }

    pub(crate) fn pending_field_offset() -> usize {
        std::mem::offset_of!(FrameStack, pending_ip)
    }

    #[inline(always)]
    pub(crate) fn settle(&mut self) {
        let pending = std::mem::take(&mut self.pending_ip);
        if pending != 0
            && let Some(top) = self.frames.last_mut()
        {
            top.ip = pending;
        }
    }

    pub(crate) fn resume_top_at(&mut self, ip: usize) {
        self.pending_ip = 0;
        if let Some(top) = self.frames.last_mut() {
            top.ip = ip;
        }
    }

    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self {
            frames: Vec::with_capacity(cap),
            pending_ip: 0,
            task_floor: 0,
            counters: None,
        }
    }

    pub(crate) fn begin_task(&mut self) -> usize {
        std::mem::replace(&mut self.task_floor, self.frames.len())
    }

    pub(crate) fn end_task(&mut self, outer: usize) {
        self.task_floor = outer;
    }

    pub(crate) fn of_task(&self) -> &[CallFrame] {
        self.frames.get(self.task_floor..).unwrap_or_default()
    }

    pub(crate) fn split_into(&mut self, from: usize, into: &mut Vec<CallFrame>) {
        self.pending_ip = 0;
        into.extend(self.frames.drain(from..));
    }

    pub(crate) fn exchange(&mut self, frames: &mut Vec<CallFrame>) {
        self.pending_ip = 0;
        std::mem::swap(&mut self.frames, frames);
    }

    pub(crate) fn set_counters(&mut self, counters: Option<Arc<ProfileCounters>>) {
        self.counters = counters;
    }

    #[inline(always)]
    pub fn push(&mut self, frame: CallFrame) {
        self.settle();
        if let Some(ref c) = self.counters {
            c.frame_pushes.fetch_add(1, Ordering::Relaxed);
        }
        self.frames.push(frame);
    }

    pub(crate) fn run_top_at(&mut self, ip: usize) {
        self.pending_ip = ip;
    }

    #[inline(always)]
    pub(crate) fn discard_top(&mut self) {
        self.pending_ip = 0;
        self.frames.truncate(self.frames.len().saturating_sub(1));
        if let Some(ref c) = self.counters {
            c.frame_pops.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[inline(always)]
    pub fn pop(&mut self) -> Option<CallFrame> {
        self.pending_ip = 0;
        let popped = self.frames.pop();
        if popped.is_some()
            && let Some(ref c) = self.counters
        {
            c.frame_pops.fetch_add(1, Ordering::Relaxed);
        }
        popped
    }
}

impl Deref for FrameStack {
    type Target = Vec<CallFrame>;

    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.frames
    }
}

impl DerefMut for FrameStack {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.frames
    }
}

impl<'a> IntoIterator for &'a FrameStack {
    type Item = &'a CallFrame;
    type IntoIter = std::slice::Iter<'a, CallFrame>;

    #[inline(always)]
    fn into_iter(self) -> Self::IntoIter {
        self.frames.iter()
    }
}

impl<'a> IntoIterator for &'a mut FrameStack {
    type Item = &'a mut CallFrame;
    type IntoIter = std::slice::IterMut<'a, CallFrame>;

    #[inline(always)]
    fn into_iter(self) -> Self::IntoIter {
        self.frames.iter_mut()
    }
}
