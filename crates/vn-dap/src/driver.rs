use std::rc::Rc;

use vn_pipeline::{CachePolicy, CapabilitySet, Request};
use vn_runtime::boot_machine;
use vn_runtime::debug::{FrameInfo, Vm};
use vn_runtime::enter_main;
use vn_types::FunctionProto;

pub struct Debuggee {
    machine: Vm,
    main: Rc<FunctionProto>,
}

impl Debuggee {
    pub fn load(program: &str) -> Result<Self, String> {
        let source = vn_pipeline::Source::file(program)
            .map_err(|e| format!("cannot load '{program}': {e}"))?;
        let canonical = source.path().to_owned();
        let session =
            vn_pipeline::Session::open(vn_pipeline::Anchor::File(std::path::Path::new(&canonical)))
                .map_err(|e| format!("cannot open project: {e}"))?;
        let compiled = session
            .compile(
                source,
                Request::executable(CachePolicy::Bypass).debuggable(),
            )
            .into_executable()
            .map_err(|e| format!("compile failed: {e}"))?;
        let mut machine = boot_machine(
            &session,
            compiled.precompiled,
            CapabilitySet::allow_all(),
            false,
            &vn_runtime::INTERPRETED,
        );
        let main = enter_main(&mut machine, Rc::new(compiled.entry_proto));
        Ok(Self { machine, main })
    }

    pub fn machine_mut(&mut self) -> &mut Vm {
        &mut self.machine
    }

    pub fn protos(&self) -> Vec<Rc<FunctionProto>> {
        let mut out = Vec::new();
        let mut seen = rustc_hash::FxHashSet::default();
        let mut stack: Vec<Rc<FunctionProto>> = vec![self.main.clone()];
        stack.extend(self.machine.ctx.modules.precompiled.values().cloned());
        while let Some(proto) = stack.pop() {
            if !seen.insert(Rc::as_ptr(&proto) as usize) {
                continue;
            }
            for entry in &proto.chunk.constants {
                if let vn_types::PoolEntry::Function(child) = entry {
                    stack.push(child.clone());
                }
            }
            out.push(proto);
        }
        out
    }

    pub fn run(mut self) -> Result<(), String> {
        self.machine
            .drive(&self.main)
            .map(drop)
            .map_err(|e| format_runtime_error(&e.message, &e.frames))
    }
}

fn format_runtime_error(message: &str, frames: &[FrameInfo]) -> String {
    let mut msg = message.to_owned();
    for frame in frames {
        msg.push_str(&format!(
            "\n    at {} ({}:{})",
            frame.fn_name, frame.file, frame.line
        ));
    }
    msg
}
