use vn_jit::clif::debug::{inspect, ClifInspection};
use vn_jit::clif::lower::gate_reason;
use vn_jit_image::JitHelpers;
use vn_types::mir::CompileKind;
use vn_types::{FunctionProto, PoolEntry};

use crate::tiers::Tier;
use crate::walk::constants_for_inspect;

#[derive(Clone, Copy, Debug)]
pub struct TierPolicy {
    pub calls_with_loops: u32,
    pub calls_without_loops: u32,
}

pub struct CompiledFunction {
    pub name: String,
    pub runtime: String,
    pub tier: Tier,
    pub inspection: Option<ClifInspection>,
    lines: Vec<u32>,
}

impl CompiledFunction {
    pub(crate) fn source_line(&self, ip: u32) -> Option<u32> {
        self.lines
            .get(ip as usize)
            .copied()
            .filter(|line| *line > 0)
    }

    pub(crate) fn describe(&self) -> String {
        match (&self.tier, &self.inspection) {
            (Tier::Clif, Some(inspection)) => {
                let activation = if inspection.framed {
                    "native, framed"
                } else if inspection.frame_aware {
                    "native, frame aware"
                } else {
                    "native"
                };
                activation.to_owned()
            }
            (Tier::Clif, None) => "native".to_owned(),
            (Tier::Gate(reason), _) => format!("interpreted, gate: {reason}"),
            (Tier::Bail(reason), _) => format!("interpreted, bail: {reason}"),
        }
    }
}

pub fn collect(
    proto: &FunctionProto,
    helpers: &JitHelpers,
    policy: TierPolicy,
) -> Vec<CompiledFunction> {
    let Ok(isa) = vn_jit::clif::shared_isa() else {
        return Vec::new();
    };
    let mut functions = Vec::new();
    walk(proto, helpers, isa, policy, true, &mut functions);
    functions
}

fn runtime_note(proto: &FunctionProto, policy: TierPolicy, is_entry: bool) -> String {
    let threshold = if proto.has_backedge() {
        policy.calls_with_loops
    } else {
        policy.calls_without_loops
    };
    if is_entry && !proto.has_backedge() {
        "the module body runs once and has no loop: the VM interprets it and never compiles it"
            .to_owned()
    } else if is_entry && proto.loops_enter_mid_run() {
        "the module body runs once: the VM compiles only its hot loops".to_owned()
    } else if threshold <= 1 {
        "the VM compiles it on its first call".to_owned()
    } else {
        format!("the VM compiles it after {threshold} calls")
    }
}

fn unit_name(name: &str, unit: CompileKind) -> String {
    match unit {
        CompileKind::Call => name.to_owned(),
        CompileKind::Loops(nest) => format!("{name} loops@{nest}"),
        CompileKind::Resume(ip) => format!("{name} resume@{ip}"),
    }
}

fn units_at_run_time(proto: &FunctionProto, is_entry: bool) -> Vec<CompileKind> {
    let nests = proto
        .mir
        .get()
        .filter(|_| is_entry)
        .map(|mir| mir.loop_nests())
        .unwrap_or_default();
    if nests.is_empty() {
        return vec![CompileKind::Call];
    }
    nests.into_iter().map(CompileKind::Loops).collect()
}

fn walk(
    proto: &FunctionProto,
    helpers: &JitHelpers,
    isa: &vn_jit::OwnedTargetIsa,
    policy: TierPolicy,
    is_entry: bool,
    out: &mut Vec<CompiledFunction>,
) {
    let runtime = runtime_note(proto, policy, is_entry);
    let name = proto.name.as_deref().unwrap_or("<module>").to_owned();
    let lines: Vec<u32> = (0..proto.chunk.code.len())
        .map(|offset| proto.chunk.lines.get_line(offset))
        .collect();
    if let Some(reason) = gate_reason(proto) {
        out.push(CompiledFunction {
            name,
            runtime,
            tier: Tier::Gate(reason),
            inspection: None,
            lines,
        });
    } else {
        let constants = constants_for_inspect(proto);
        for unit in units_at_run_time(proto, is_entry) {
            let inspection = inspect(proto, &constants, helpers, isa, unit);
            let tier = match &inspection.route {
                Ok(()) => Tier::Clif,
                Err(reason) => Tier::Bail(reason.clone()),
            };
            out.push(CompiledFunction {
                name: unit_name(&name, unit),
                runtime: runtime.clone(),
                tier,
                inspection: Some(inspection),
                lines: lines.clone(),
            });
        }
    }
    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(function) = entry {
            walk(function, helpers, isa, policy, false, out);
        }
    }
}

pub(crate) fn header(title: &str, functions: &[CompiledFunction]) -> String {
    let native = functions
        .iter()
        .filter(|function| function.tier == Tier::Clif)
        .count();
    format!(
        "; {title}\n; {} function(s): {native} native, {} interpreted\n",
        functions.len(),
        functions.len() - native
    )
}

pub fn render_clif(functions: &[CompiledFunction]) -> String {
    let mut out = header(
        "Varn Cranelift IR; `@NNNN` is the bytecode offset an instruction was made from",
        functions,
    );
    for function in functions {
        out.push_str(&format!(
            "\nfn {} [{}]\n",
            function.name,
            function.describe()
        ));
        out.push_str(&format!("  ; at run time: {}\n", function.runtime));
        let Some(ir) = function
            .inspection
            .as_ref()
            .and_then(|inspection| inspection.clif_ir.as_ref())
        else {
            continue;
        };
        for text in ir.lines() {
            out.push_str(&annotated(function, text));
            out.push('\n');
        }
    }
    out
}

fn annotated(function: &CompiledFunction, text: &str) -> String {
    let trimmed = text.trim_start();
    let line = trimmed
        .strip_prefix('@')
        .and_then(|rest| rest.get(..4))
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .and_then(|ip| function.source_line(ip));
    match line {
        Some(line) => format!("  {text}  ; line {line}"),
        None => format!("  {text}"),
    }
}
