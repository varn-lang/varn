use std::collections::BTreeMap;

use vn_core::OpCode;
use vn_tir::{Coverage, TirModule};
use vn_types::{FunctionProto, PoolEntry};

use crate::flags::DebugFlags;
use crate::render::truncate;

use vn_core::term::terminal;
use vn_core::term::terminal::{Align, Section};

pub struct EntrySource<'a> {
    pub module: &'a TirModule,
    pub source: &'a str,
}

type Instructions = BTreeMap<(String, String), Vec<u32>>;

pub fn debug_typeloss(
    proto: &FunctionProto,
    entry: Option<EntrySource<'_>>,
    flags: &DebugFlags,
    module: Option<&str>,
) {
    let mut instructions = Instructions::new();
    collect(proto, flags, &mut instructions);
    let types = entry.map(|entry| static_types(&entry, flags));
    let nothing = instructions.is_empty() && types.as_ref().is_none_or(BTreeMap::is_empty);
    if nothing && module.is_some() {
        return;
    }
    if let Some(m) = module {
        terminal::tagged("module", m);
    }
    Section::new("typeloss")
        .subtitle(proto.name.as_deref().unwrap_or("<top-level>"))
        .color(|c| c.blue())
        .print();
    if let Some(types) = types.as_ref().filter(|types| !types.is_empty()) {
        let mut table = terminal::Table::new(["función", "sin tipo estático", "líneas"]).align([
            Align::Left,
            Align::Left,
            Align::Left,
        ]);
        for ((function, what), lines) in types {
            table.row([
                truncate(function, 28).to_string(),
                what.clone(),
                list(lines),
            ]);
        }
        table.print();
    }
    if !instructions.is_empty() {
        let mut table = terminal::Table::new(["función", "instrucción de enlace tardío", "líneas"])
            .align([Align::Left, Align::Left, Align::Left]);
        for ((function, op), lines) in &instructions {
            table.row([truncate(function, 28).to_string(), op.clone(), list(lines)]);
        }
        table.print();
    }
    if nothing {
        terminal::info(match types {
            Some(_) => "ningún tipo dinámico ni instrucción de enlace tardío",
            None => "ninguna instrucción de enlace tardío (tipos no revisados)",
        });
    }
    Section::new("typeloss").close();
}

fn list(lines: &[u32]) -> String {
    let mut shown: Vec<u32> = lines.iter().copied().filter(|line| *line > 0).collect();
    shown.sort_unstable();
    shown.dedup();
    if shown.is_empty() {
        return "declaración".to_owned();
    }
    shown
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn static_types(entry: &EntrySource<'_>, flags: &DebugFlags) -> Instructions {
    let starts = vn_compiler::line_starts_of(entry.source);
    let mut out = Instructions::new();
    for loss in Coverage::of(entry.module).losses {
        if !selected(&loss.function, flags) {
            continue;
        }
        let what = if loss.by_name {
            format!("{} (por nombre)", loss.reason)
        } else {
            loss.reason.to_owned()
        };
        let line = loss
            .at
            .map_or(0, |at| starts.partition_point(|start| *start <= at) as u32);
        out.entry((loss.function.to_string(), what))
            .or_default()
            .push(line);
    }
    out
}

fn selected(name: &str, flags: &DebugFlags) -> bool {
    flags
        .fn_filter
        .as_ref()
        .is_none_or(|needle| name.contains(needle.as_str()))
}

fn collect(proto: &FunctionProto, flags: &DebugFlags, out: &mut Instructions) {
    let name = proto.name.as_deref().unwrap_or("<module>");
    if selected(name, flags) {
        scan(proto, name, out);
    }
    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(f) = entry {
            collect(f, flags, out);
        }
    }
}

fn scan(proto: &FunctionProto, name: &str, out: &mut Instructions) {
    let code = &proto.chunk.code;
    let mut ip = 0usize;
    while ip < code.len() {
        let Some(layout) = vn_types::bytecode::layout(code, ip, &proto.chunk.constants) else {
            break;
        };
        let op: OpCode = layout.op;
        if op.is_late_bound() {
            let line = proto.chunk.lines.get_line(ip);
            out.entry((name.to_owned(), format!("{op:?}")))
                .or_default()
                .push(line);
        }
        ip += layout.len;
    }
}
