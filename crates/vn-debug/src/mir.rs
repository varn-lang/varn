use std::fmt::Write;

use vn_compiler::dump::{inst_kind, terminator};
use vn_types::chunk::PoolEntry;
use vn_types::mir::{MirInst, MirOp, MirProto};
use vn_types::ssa::{SsaBinOp, SsaOp, ValueId};
use vn_types::FunctionProto;

pub fn render_mir(entry: &FunctionProto) -> String {
    let mut out = String::new();
    walk(entry, &mut out);
    out
}

fn walk(proto: &FunctionProto, out: &mut String) {
    let name = proto.name.as_deref().unwrap_or("<module>");
    if let Some(mir) = proto.mir.get() {
        function(name, mir, out);
    } else {
        let why = proto.mir.unavailable().unwrap_or("it does not decode");
        let _ = writeln!(out, "fn {name}: no MIR: {why}\n");
    }
    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(child) = entry {
            walk(child, out);
        }
    }
}

fn function(name: &str, mir: &MirProto, out: &mut String) {
    let _ = writeln!(out, "fn {name}:");
    for (index, block) in mir.blocks.iter().enumerate() {
        let params: Vec<String> = block
            .params
            .iter()
            .map(|p| format!("v{}: {:?}", p.0, mir.values[p.0 as usize].ty))
            .collect();
        let _ = writeln!(out, "  b{index}({}):", params.join(", "));
        for inst in &block.insts {
            let text = match &inst.op {
                MirOp::Source(op) => format!("{}{}", inst_kind(op), cold_path_mark(mir, inst)),
                MirOp::Forward { value } => format!("forward v{}", value.0),
                MirOp::RefreshView { view, array } => {
                    format!("refresh v{} of v{}", view.0, array.0)
                }
                MirOp::ArrayView { array, kind } => format!("view v{} {kind:?}", array.0),
                MirOp::ElementLoad {
                    view,
                    array,
                    index,
                    checked,
                } => format!(
                    "load v{}[v{}] of v{}{}",
                    view.0,
                    index.0,
                    array.0,
                    unchecked_mark(*checked)
                ),
                MirOp::ElementStore {
                    view,
                    array,
                    index,
                    value,
                    checked,
                } => format!(
                    "store v{}[v{}] = v{} of v{}{}",
                    view.0,
                    index.0,
                    value.0,
                    array.0,
                    unchecked_mark(*checked)
                ),
                MirOp::TextLoad {
                    view,
                    text,
                    index,
                    read,
                } => format!("text v{}[v{}] of v{} {read:?}", view.0, index.0, text.0),
                MirOp::Covers { guards } => format!("covers {}", covers(guards)),
            };
            let text = format!("{text}{}", unwind(mir, inst.dest));
            let _ = match inst.dest {
                Some(dest) => writeln!(
                    out,
                    "    v{}: {:?} = {text}",
                    dest.0, mir.values[dest.0 as usize].ty
                ),
                None => writeln!(out, "    {text}"),
            };
        }
        let _ = writeln!(out, "    {}", terminator(&block.term));
    }
    out.push('\n');
}

fn cold_path_mark(mir: &MirProto, inst: &MirInst) -> &'static str {
    let proven = |values: &[ValueId]| {
        inst.dest.is_some_and(|dest| {
            values
                .binary_search_by_key(&dest.0, |value| value.0)
                .is_ok()
        })
    };
    let faults = match inst.op.source() {
        Some(SsaOp::Binary {
            op: SsaBinOp::IntAdd | SsaBinOp::IntSub,
            ..
        }) => !proven(&mir.facts.no_overflow) && !proven(&mir.facts.in_range),
        Some(SsaOp::Binary {
            op: SsaBinOp::IntMul,
            ..
        }) => !proven(&mir.facts.no_overflow),
        Some(SsaOp::Binary {
            op: SsaBinOp::IntDiv | SsaBinOp::IntMod,
            ..
        }) => true,
        Some(_) | None => false,
    };
    if faults {
        " checked"
    } else {
        ""
    }
}

fn unwind(mir: &MirProto, dest: Option<ValueId>) -> String {
    dest.map_or(&[][..], |dest| mir.unwind_at(dest))
        .iter()
        .map(|s| format!(" unwind v{}[{}]=v{}", s.object.0, s.slot, s.value.0))
        .collect()
}

fn unchecked_mark(checked: bool) -> &'static str {
    if checked {
        ""
    } else {
        " unchecked"
    }
}

fn covers(guards: &[(ValueId, i64)]) -> String {
    guards
        .iter()
        .map(|(view, need)| format!("v{} >= {need}", view.0))
        .collect::<Vec<_>>()
        .join(", ")
}
