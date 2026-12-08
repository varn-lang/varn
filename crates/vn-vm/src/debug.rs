use rustc_hash::FxHashMap;
use std::rc::Rc;

use crate::value::VmValue;
use vn_types::chunk::LocalPlace;
use vn_types::NativeCtx;

pub type BreakTable = FxHashMap<(usize, usize), ()>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    In,
    Over,
    Out,
}

#[derive(Clone, Copy)]
pub struct StepState {
    pub kind: StepKind,
    pub depth: usize,
    pub line: u32,
}

impl StepState {
    pub fn should_stop(&self, depth: usize, line: u32) -> bool {
        match self.kind {
            StepKind::In => line != self.line,
            StepKind::Over => depth <= self.depth && line != self.line,
            StepKind::Out => depth < self.depth,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum StopReason {
    Breakpoint,
    Step,
    Exception(String),
}

pub trait Debugger {
    fn paused(&mut self, ctx: &mut crate::exec::ExecCtx, reason: StopReason);
}

#[derive(Default)]
pub struct DebugSession {
    pub breaks: Option<Rc<BreakTable>>,
    pub step: Option<StepState>,
    pub break_on_throw: bool,
    pub debugger: Option<Box<dyn Debugger>>,
}

pub type SharedDebug = Rc<std::cell::RefCell<DebugSession>>;

pub fn build_break_table(entries: &[(usize, usize)]) -> Rc<BreakTable> {
    let mut table = BreakTable::default();
    for e in entries {
        table.insert(*e, ());
    }
    Rc::new(table)
}

fn resumes_a_generator(code: &[u16], pc: usize) -> bool {
    match code
        .get(pc)
        .and_then(|&word| vn_core::OpCode::from_u16(word & 0xFF))
    {
        Some(vn_core::OpCode::GenRestore) => true,
        Some(vn_core::OpCode::GenLoad) => {
            code.get(pc + 2) == Some(&vn_types::ssa::generator_slot::INPUT)
        }
        Some(_) | None => false,
    }
}

pub fn pcs_for_line(proto: &vn_types::FunctionProto, line: u32) -> Vec<usize> {
    let mapping = &proto.chunk.lines;
    let mut out = Vec::new();
    let mut base = 0usize;
    for entry in &mapping.entries {
        if entry.line == line && !resumes_a_generator(&proto.chunk.code, base) {
            out.push(base);
        }
        base += entry.count as usize;
    }
    out
}

impl crate::exec::ExecCtx {
    pub fn pause_debugger(&mut self, reason: StopReason) {
        let Some(shared) = self.debug.clone() else {
            return;
        };
        let taken = {
            let mut session = shared.borrow_mut();
            let taken = session.debugger.take();
            if taken.is_some() {
                session.step = None;
            }
            taken
        };
        if let Some(mut debugger) = taken {
            debugger.paused(self, reason);
            shared.borrow_mut().debugger = Some(debugger);
        }
    }
}

#[derive(Clone, Debug)]
pub struct DebugFrame {
    pub fn_name: String,
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct DebugVar {
    pub name: String,
    pub value: String,
    pub expandable: Option<VmValue>,
}

fn instance_fields(ctx: &crate::exec::ExecCtx, value: VmValue) -> Option<Vec<(String, VmValue)>> {
    if !value.is_heap() {
        return None;
    }
    let instance = ctx.heap.instance(value.as_heap())?;
    let class = vn_types::ClassObj::find_by_id(instance.class_id)?;
    Some(
        class
            .layout()
            .fields
            .iter()
            .filter_map(|field| {
                instance
                    .read_field(field)
                    .map(|v| (field.name.to_string(), v))
            })
            .collect(),
    )
}

fn describe(ctx: &crate::exec::ExecCtx, name: String, value: VmValue) -> DebugVar {
    let composite = ctx.is_array(value)
        || ctx.is_object(value)
        || ctx.as_map(value).is_some()
        || ctx.as_set(value).is_some()
        || instance_fields(ctx, value).is_some();
    DebugVar {
        name,
        value: ctx.heap.str_repr(value),
        expandable: composite.then_some(value),
    }
}

pub fn snapshot_children(ctx: &crate::exec::ExecCtx, value: VmValue) -> Vec<DebugVar> {
    let mut entries: Vec<(String, VmValue)> = Vec::new();
    if let Some(fields) = instance_fields(ctx, value) {
        entries = fields;
    } else if ctx.is_array(value) {
        for index in 0..ctx.array_len(value) {
            if let Some(item) = ctx.array_get(value, index) {
                entries.push((index.to_string(), item));
            }
        }
    } else if let Some(map) = ctx.as_map(value) {
        for (key, item) in map.read().iter() {
            entries.push((ctx.heap.str_repr(key.0), *item));
        }
    } else if let Some(set) = ctx.as_set(value) {
        for (index, key) in set.read().iter().enumerate() {
            entries.push((index.to_string(), key.0));
        }
    } else {
        ctx.object_for_each(value, &mut |name, item| {
            entries.push((name.to_owned(), item))
        });
    }
    entries
        .into_iter()
        .map(|(name, item)| describe(ctx, name, item))
        .collect()
}

pub fn snapshot_globals(
    ctx: &crate::exec::ExecCtx,
    frame_index: usize,
    modules: &[Rc<vn_types::FunctionProto>],
) -> Vec<DebugVar> {
    let Some(frame) = ctx.frames.iter().rev().nth(frame_index) else {
        return Vec::new();
    };
    let closure = frame.closure();
    let Some(module) = modules.iter().find(|module| {
        !module.debug_globals.is_empty()
            && module.chunk.source_file == closure.proto.chunk.source_file
    }) else {
        return Vec::new();
    };
    module
        .debug_globals
        .iter()
        .enumerate()
        .filter(|(slot, _)| *slot != vn_core::well_known::MAIN_SLOT as usize)
        .filter_map(|(slot, name)| {
            let value = ctx
                .globals_ref()
                .get_by_index(closure.module_base as usize + slot)?;
            (!value.is_null()).then(|| describe(ctx, name.to_string(), value))
        })
        .collect()
}

pub fn snapshot_frames(ctx: &crate::exec::ExecCtx) -> Vec<DebugFrame> {
    let depth = ctx.frames.len();
    let mut out = Vec::with_capacity(depth);
    for (i, f) in ctx.frames.iter().rev().enumerate() {
        let proto = f.closure().proto.clone();
        let fn_name = proto
            .name
            .as_deref()
            .map(|s| s.to_owned())
            .unwrap_or_else(|| "<anonymous>".to_owned());
        let raw_file = proto.chunk.source_file.as_ref();
        let file = match raw_file.strip_prefix(r"\\?\") {
            Some(stripped) => stripped.to_owned(),
            None => raw_file.to_owned(),
        };
        let raw_line = if i == 0 {
            proto.chunk.lines.get_line(f.ip)
        } else {
            proto.chunk.lines.get_line(f.ip.saturating_sub(1))
        };
        let line = if raw_line > 0 { raw_line } else { 1 };
        out.push(DebugFrame {
            fn_name,
            file,
            line,
        });
    }
    out
}

pub fn snapshot_vars(ctx: &crate::exec::ExecCtx, frame_index: usize) -> Vec<DebugVar> {
    let depth = ctx.frames.len();
    if frame_index >= depth {
        return Vec::new();
    }
    let frame = &ctx.frames[depth - 1 - frame_index];
    let proto = frame.closure().proto.clone();
    let ip = if frame_index == 0 {
        frame.ip
    } else {
        frame.ip.saturating_sub(1)
    };
    let line = proto.chunk.lines.get_line(ip);
    let visible: std::collections::BTreeMap<&str, LocalPlace> = proto
        .locals
        .iter()
        .filter(|local| line > local.after_line && line <= local.through_line)
        .map(|local| (local.name.as_ref(), local.place))
        .collect();
    visible
        .into_iter()
        .map(|(name, place)| {
            let val: VmValue = match place {
                LocalPlace::Register(register) => {
                    ctx.stack.box_reg(frame.base, usize::from(register))
                }
                LocalPlace::Capture(index) => {
                    frame.closure().upvalues[usize::from(index)].read(&ctx.stack)
                }
            };
            describe(ctx, name.to_owned(), val)
        })
        .collect()
}
