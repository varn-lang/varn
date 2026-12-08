use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{json, Value};
use vn_modules::library::Distribution;
use vn_runtime::debug::{
    snapshot_children, snapshot_frames, snapshot_globals, snapshot_vars, DebugVar, Debugger,
    ExecCtx, SharedDebug, StepKind, StepState, StopReason,
};
use vn_types::{FunctionProto, VmValue};

use crate::breakpoints::Breakpoints;
use crate::channel::Channel;
use crate::driver::Debuggee;
use crate::protocol::{LaunchArgs, Request, SetBreakpointsArgs};

const THROWN_FILTER: &str = "thrown";

#[derive(Clone, Copy)]
enum Reference {
    Locals(usize),
    Globals(usize),
    Value(VmValue),
}

struct Adapter {
    channel: Channel,
    breakpoints: Breakpoints,
    entry_pending: bool,
    break_on_throw: bool,
    session: Option<SharedDebug>,
    modules: Vec<Rc<FunctionProto>>,
    references: Vec<Reference>,
}

impl Adapter {
    fn new(channel: Channel) -> Self {
        Self {
            channel,
            breakpoints: Breakpoints::default(),
            entry_pending: false,
            break_on_throw: false,
            session: None,
            modules: Vec::new(),
            references: Vec::new(),
        }
    }

    fn set_breakpoints(&mut self, request: &Request) -> Result<Option<Value>, String> {
        let args: SetBreakpointsArgs = request
            .arguments
            .clone()
            .and_then(|v| serde_json::from_value(v).ok())
            .ok_or_else(|| "bad setBreakpoints arguments".to_string())?;
        let path = args.source.path.or(args.source.name).unwrap_or_default();
        let lines: Vec<u32> = args
            .breakpoints
            .unwrap_or_default()
            .iter()
            .map(|b| b.line)
            .collect();
        let verified = self.breakpoints.set(&path, &lines);
        let body: Vec<Value> = lines
            .iter()
            .zip(verified)
            .map(|(line, verified)| json!({"verified": verified, "line": line}))
            .collect();
        Ok(Some(json!({"breakpoints": body})))
    }

    fn set_exception_breakpoints(&mut self, request: &Request) {
        self.break_on_throw = request
            .arguments
            .as_ref()
            .and_then(|v| v.get("filters"))
            .and_then(Value::as_array)
            .is_some_and(|filters| filters.iter().any(|f| f.as_str() == Some(THROWN_FILTER)));
        if let Some(session) = &self.session {
            session.borrow_mut().break_on_throw = self.break_on_throw;
        }
    }

    fn reference(&mut self, reference: Reference) -> usize {
        self.references.push(reference);
        self.references.len()
    }

    fn variables(&mut self, ctx: &ExecCtx, reference: i64) -> Result<Option<Value>, String> {
        let reference = usize::try_from(reference - 1)
            .ok()
            .and_then(|index| self.references.get(index).copied())
            .ok_or_else(|| "bad variablesReference".to_string())?;
        let found: Vec<DebugVar> = match reference {
            Reference::Locals(frame) => snapshot_vars(ctx, frame),
            Reference::Globals(frame) => snapshot_globals(ctx, frame, &self.modules),
            Reference::Value(value) => snapshot_children(ctx, value),
        };
        let variables: Vec<Value> = found
            .into_iter()
            .map(|v| {
                let child = v
                    .expandable
                    .map_or(0, |value| self.reference(Reference::Value(value)));
                json!({"name": v.name, "value": v.value, "variablesReference": child})
            })
            .collect();
        Ok(Some(json!({"variables": variables})))
    }

    fn disconnect(&mut self, request: &Request) -> ! {
        self.channel.respond(request, Ok(None));
        self.channel.event("terminated", None);
        std::process::exit(0)
    }

    fn serve_pause(&mut self, ctx: &mut ExecCtx, session: &SharedDebug) {
        self.references.clear();
        while let Some(request) = self.channel.read() {
            let step = match request.command.as_str() {
                "continue" => None,
                "next" => Some(StepKind::Over),
                "stepIn" => Some(StepKind::In),
                "stepOut" => Some(StepKind::Out),
                "disconnect" | "terminate" => self.disconnect(&request),
                _ => {
                    let result = self.inspect(ctx, &request);
                    self.channel.respond(&request, result);
                    continue;
                }
            };
            if let Some(kind) = step {
                session.borrow_mut().step = Some(StepState {
                    kind,
                    depth: ctx.frames.len(),
                    line: snapshot_frames(ctx).first().map_or(0, |frame| frame.line),
                });
            }
            self.channel
                .respond(&request, Ok(Some(json!({"allThreadsContinued": true}))));
            return;
        }
        std::process::exit(0)
    }

    fn inspect(&mut self, ctx: &ExecCtx, request: &Request) -> Result<Option<Value>, String> {
        let argument = |name: &str| {
            request
                .arguments
                .as_ref()
                .and_then(|v| v.get(name))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        };
        match request.command.as_str() {
            "setBreakpoints" => self.set_breakpoints(request),
            "setExceptionBreakpoints" => {
                self.set_exception_breakpoints(request);
                Ok(None)
            }
            "threads" => Ok(Some(threads())),
            "stackTrace" => {
                let frames: Vec<Value> = snapshot_frames(ctx)
                    .iter()
                    .enumerate()
                    .map(|(id, frame)| {
                        json!({
                            "id": id,
                            "name": frame.fn_name,
                            "source": {"name": short_name(&frame.file), "path": frame.file},
                            "line": frame.line,
                            "column": 1,
                        })
                    })
                    .collect();
                let total = frames.len();
                Ok(Some(json!({"stackFrames": frames, "totalFrames": total})))
            }
            "scopes" => {
                let frame =
                    usize::try_from(argument("frameId")).map_err(|_| "bad frameId".to_string())?;
                let locals = self.reference(Reference::Locals(frame));
                let globals = self.reference(Reference::Globals(frame));
                Ok(Some(json!({"scopes": [
                    {"name": "Locals", "variablesReference": locals, "expensive": false},
                    {"name": "Globals", "variablesReference": globals, "expensive": false},
                ]})))
            }
            "variables" => self.variables(ctx, argument("variablesReference")),
            other => Err(format!("unsupported command: {other}")),
        }
    }
}

struct Frontend {
    adapter: Rc<RefCell<Adapter>>,
    session: SharedDebug,
}

impl Debugger for Frontend {
    fn paused(&mut self, ctx: &mut ExecCtx, reason: StopReason) {
        let mut adapter = self.adapter.borrow_mut();
        let (reason, text) = if std::mem::take(&mut adapter.entry_pending) {
            ("entry", None)
        } else {
            match reason {
                StopReason::Breakpoint => ("breakpoint", None),
                StopReason::Step => ("step", None),
                StopReason::Exception(description) => ("exception", Some(description)),
            }
        };
        adapter.channel.event(
            "stopped",
            Some(json!({"reason": reason, "threadId": 1, "text": text})),
        );
        adapter.serve_pause(ctx, &self.session);
    }
}

pub fn run(distribution: Distribution, address: &str) -> std::io::Result<()> {
    let adapter = Rc::new(RefCell::new(Adapter::new(Channel::connect(address)?)));
    let mut debuggee: Option<Debuggee> = None;
    loop {
        let Some(request) = adapter.borrow_mut().channel.read() else {
            return Ok(());
        };
        match request.command.as_str() {
            "initialize" => {
                let mut adapter = adapter.borrow_mut();
                adapter.channel.respond(
                    &request,
                    Ok(Some(json!({
                        "supportsConfigurationDoneRequest": true,
                        "supportsTerminateDebuggee": true,
                        "supportsRestartRequest": false,
                        "exceptionBreakpointFilters": [
                            {"filter": THROWN_FILTER, "label": "Thrown errors", "default": false},
                        ],
                    }))),
                );
                adapter.channel.event("initialized", None);
            }
            "launch" => {
                let result = launch(distribution.clone(), &adapter, &request).map(|loaded| {
                    debuggee = Some(loaded);
                    None
                });
                adapter.borrow_mut().channel.respond(&request, result);
            }
            "configurationDone" => {
                adapter.borrow_mut().channel.respond(&request, Ok(None));
                if let Some(debuggee) = debuggee.take() {
                    let outcome = debuggee.run();
                    if let Err(message) = outcome {
                        eprintln!("{message}");
                    }
                    adapter.borrow_mut().channel.event("terminated", None);
                }
            }
            "setBreakpoints" => {
                let mut adapter = adapter.borrow_mut();
                let result = adapter.set_breakpoints(&request);
                adapter.channel.respond(&request, result);
            }
            "setExceptionBreakpoints" => {
                let mut adapter = adapter.borrow_mut();
                adapter.set_exception_breakpoints(&request);
                adapter.channel.respond(&request, Ok(None));
            }
            "threads" => adapter
                .borrow_mut()
                .channel
                .respond(&request, Ok(Some(threads()))),
            "disconnect" | "terminate" => adapter.borrow_mut().disconnect(&request),
            other => {
                let message = format!("unsupported command: {other}");
                adapter.borrow_mut().channel.respond(&request, Err(message));
            }
        }
    }
}

fn launch(
    distribution: Distribution,
    adapter: &Rc<RefCell<Adapter>>,
    request: &Request,
) -> Result<Debuggee, String> {
    let args: LaunchArgs = request
        .arguments
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let program = args
        .program
        .ok_or_else(|| "launch requires a program path".to_string())?;
    let mut debuggee = Debuggee::load(distribution, &program)?;
    let session = debuggee.machine_mut().ctx.debug_session();
    if args.stop_on_entry {
        session.borrow_mut().step = Some(StepState {
            kind: StepKind::In,
            depth: usize::MAX,
            line: u32::MAX,
        });
    }
    session.borrow_mut().debugger = Some(Box::new(Frontend {
        adapter: Rc::clone(adapter),
        session: Rc::clone(&session),
    }));
    let mut adapter = adapter.borrow_mut();
    adapter.entry_pending = args.stop_on_entry;
    adapter.modules = debuggee.protos();
    session.borrow_mut().break_on_throw = adapter.break_on_throw;
    adapter.session = Some(Rc::clone(&session));
    let modules = adapter.modules.clone();
    adapter.breakpoints.bind(modules, session);
    Ok(debuggee)
}

fn threads() -> Value {
    json!({"threads": [{"id": 1, "name": "main"}]})
}

fn short_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
