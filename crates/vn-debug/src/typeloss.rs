use std::fmt::Write as _;

use vn_core::OpCode;
use vn_types::bytecode::{ConstKind, ImmKind, Operand};
use vn_types::{FunctionProto, PoolEntry};

use crate::render::truncate;

use crate::flags::DebugFlags;

use vn_core::term::chalk::chalk;
use vn_core::term::terminal;
use vn_core::term::terminal::{Align, Section};

const PAIRS: &[(OpCode, OpCode)] = &[
    (OpCode::AddInt, OpCode::Add),
    (OpCode::SubInt, OpCode::Sub),
    (OpCode::MulInt, OpCode::Mul),
    (OpCode::EqInt, OpCode::Eq),
    (OpCode::NeqInt, OpCode::Neq),
    (OpCode::EqStr, OpCode::Eq),
    (OpCode::NeqStr, OpCode::Neq),
    (OpCode::EqBool, OpCode::Eq),
    (OpCode::NeqBool, OpCode::Neq),
    (OpCode::EqChar, OpCode::Eq),
    (OpCode::NeqChar, OpCode::Neq),
    (OpCode::LtInt, OpCode::Lt),
    (OpCode::GtInt, OpCode::Gt),
    (OpCode::GetFixedField, OpCode::GetProperty),
    (OpCode::SetFixedField, OpCode::SetProperty),
    (OpCode::ArrayGetIndex, OpCode::GetIndex),
    (OpCode::BytesGetIndex, OpCode::GetIndex),
    (OpCode::MapGetIndex, OpCode::GetIndex),
    (OpCode::ArraySetIndex, OpCode::SetIndex),
    (OpCode::BytesSetIndex, OpCode::SetIndex),
    (OpCode::MapSetIndex, OpCode::SetIndex),
    (OpCode::InvokeVirtual, OpCode::CallMethod),
];

#[derive(Default)]
struct Counts {
    typed: usize,
    generic: usize,

    by_op: Vec<(String, usize)>,

    members: Vec<String>,

    /// Sorted unique inline-cache call-site ids observed on generic ops.
    /// A site with an IC slot gets shape-feedback specialization at runtime;
    /// a generic op with no slot runs fully megamorphic.
    ics: Vec<u16>,
}

pub fn debug_typeloss(proto: &FunctionProto, flags: &DebugFlags, module: Option<&str>) {
    let mut rows: Vec<(String, Counts)> = Vec::new();
    collect(proto, flags, &mut rows);
    rows.retain(|(_, c)| c.generic > 0);
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.generic));

    if rows.is_empty() {
        if module.is_some() {
            return;
        }
        Section::new("typeloss")
            .subtitle(proto.name.as_deref().unwrap_or("<top-level>"))
            .color(|c| c.blue())
            .print();
        terminal::info("cada opcode tipado que el emisor pudo elegir, lo eligió");
        Section::new("typeloss").close();
        return;
    }

    if let Some(m) = module {
        terminal::tagged("module", m);
    }
    Section::new("typeloss")
        .subtitle(proto.name.as_deref().unwrap_or("<top-level>"))
        .color(|c| c.blue())
        .print();

    let mut table = terminal::Table::new(["función", "genérico", "tipado", "qué quedó genérico"])
        .align([Align::Left, Align::Right, Align::Right, Align::Left]);
    for (name, c) in &rows {
        let mut detail = c
            .by_op
            .iter()
            .map(|(op, n)| {
                if *n == 1 {
                    op.clone()
                } else {
                    format!("{op}×{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !c.members.is_empty() {
            let _ = write!(detail, "  ·  {}", c.members.join(" "));
        }
        if !c.ics.is_empty() {
            let ids = c
                .ics
                .iter()
                .map(|id| format!("ic{id}"))
                .collect::<Vec<_>>()
                .join(",");
            let _ = write!(detail, "  [IC {ids}]");
        } else if c.generic > 0 {
            let _ = write!(detail, "  [sin IC: megamórfico]");
        }
        table.row([
            truncate(name, 28).to_string(),
            c.generic.to_string(),
            c.typed.to_string(),
            detail,
        ]);
    }
    table.print();
    terminal::log(format!(
        "  {}",
        chalk(
            "El siguiente paso es `-p check:types` (¿el checker conoce receptor y miembro?) \
             y `-p tir` (¿la resolución publica slot o ByName?). Un `ByName` con receptor \
             `Dynamic(Shape)` es diseño —récords sin slots estáticos—, no inferencia."
        )
        .dim()
    ));
    Section::new("typeloss").close();
}

fn collect(proto: &FunctionProto, flags: &DebugFlags, out: &mut Vec<(String, Counts)>) {
    let name = proto.name.as_deref().unwrap_or("<module>");
    if flags
        .fn_filter
        .as_ref()
        .is_none_or(|needle| name.contains(needle.as_str()))
    {
        out.push((name.to_owned(), count_one(proto)));
    }
    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(f) = entry {
            collect(f, flags, out);
        }
    }
}

fn count_one(proto: &FunctionProto) -> Counts {
    let mut c = Counts::default();
    let mut generic: Vec<(String, usize)> = Vec::new();
    let code = &proto.chunk.code;
    let pool = &proto.chunk.constants;
    let mut ip = 0usize;
    while ip < code.len() {
        let Some(layout) = vn_types::bytecode::layout(code, ip, pool) else {
            break;
        };
        let op = layout.op;
        if matches!(op, OpCode::GetProperty | OpCode::SetProperty) {
            let name = layout.operands.iter().find_map(|o| match *o {
                Operand::Const {
                    word,
                    kind: ConstKind::Name,
                } => match code.get(ip + word).and_then(|&i| pool.get(i as usize)) {
                    Some(PoolEntry::Literal(vn_types::Literal::Str(s))) => Some(s.to_string()),
                    None | Some(_) => None,
                },
                Operand::Reg { .. }
                | Operand::Run { .. }
                | Operand::Fixed { .. }
                | Operand::Const { .. }
                | Operand::Imm { .. }
                | Operand::Jump { .. } => None,
            });
            if let Some(name) = name
                && !c.members.contains(&name)
            {
                c.members.push(name);
            }
        }
        for (typed, _) in PAIRS {
            if op == *typed {
                c.typed += 1;
                break;
            }
        }
        for (_, gen_op) in PAIRS {
            if op == *gen_op {
                c.generic += 1;
                let label = format!("{op:?}");
                match generic.iter_mut().find(|(n, _)| *n == label) {
                    Some((_, n)) => *n += 1,
                    None => generic.push((label, 1)),
                }
                if let Some(site) = layout.operands.iter().find_map(|o| match *o {
                    Operand::Imm {
                        at,
                        kind: ImmKind::CallSite,
                    } => Some(at.read(code, ip)),
                    Operand::Reg { .. }
                    | Operand::Run { .. }
                    | Operand::Fixed { .. }
                    | Operand::Const { .. }
                    | Operand::Imm { .. }
                    | Operand::Jump { .. } => None,
                }) && !c.ics.contains(&site)
                {
                    c.ics.push(site);
                }
                break;
            }
        }
        ip += layout.len;
    }
    generic.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    c.by_op = generic;
    c.ics.sort_unstable();
    c
}
