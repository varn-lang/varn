use std::fmt::Write;

use vn_compiler::dump::{inst_kind, terminator};
use vn_types::chunk::PoolEntry;
use vn_types::mir::MirProto;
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
            let text = inst_kind(&inst.op);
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
