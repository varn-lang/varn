use vn_jit::clif::debug::{ClifInspection, CodeBytes};
use vn_jit_image::{AbsSym, JitHelpers};

use crate::loops::shortest_iterations;
use crate::machine::{header, CompiledFunction};
use crate::provenance::{annotate_calls, Location, Step, Value};

struct Decoded {
    offset: u64,
    text: String,
    target: Option<u64>,
    note: Option<String>,
    is_call: bool,
    step: Step,
}

pub struct Listing<'a> {
    pub source: &'a str,
    pub helpers: &'a JitHelpers,
    pub with_wrapper: bool,
}

pub fn render_machine_code(functions: &[CompiledFunction], listing: &Listing) -> String {
    let mut out = header(
        &format!("Varn machine code made by Cranelift for {}", host()),
        functions,
    );
    let source: Vec<&str> = listing.source.lines().collect();
    for function in functions {
        out.push_str(&format!(
            "\nfn {} [{}]\n",
            function.name,
            function.describe()
        ));
        out.push_str(&format!("  ; at run time: {}\n", function.runtime));
        let Some(inspection) = &function.inspection else {
            continue;
        };
        if let Some(code) = &inspection.code {
            render_code(function, inspection, code, listing, &source, &mut out);
        }
    }
    out
}

fn render_code(
    function: &CompiledFunction,
    inspection: &ClifInspection,
    code: &CodeBytes,
    listing: &Listing,
    source: &[&str],
    out: &mut String,
) {
    for reason in &inspection.fa_reasons {
        out.push_str(&format!("  ; frame aware: {reason}\n"));
    }
    let length = code.bytes.len();
    let raw_end = (code.raw_off + code.raw_len).min(length);
    let raw_start = code.raw_off.min(length);
    let body = disassemble(code, listing.helpers, raw_start, raw_end);
    out.push_str(&format!(
        "  ; size: {} bytes, {} instructions, {} calls\n",
        raw_end - raw_start,
        body.len(),
        body.iter().filter(|decoded| decoded.is_call).count()
    ));
    let steps: Vec<&Step> = body.iter().map(|decoded| &decoded.step).collect();
    for cost in shortest_iterations(&steps) {
        let line = location_at(&code.locations, cost.header)
            .and_then(|ip| function.source_line(ip))
            .map_or_else(|| "-".to_owned(), |line| line.to_string());
        out.push_str(&format!(
            "  ; loop at {:04x}, line {line}: {} instructions per iteration at least\n",
            cost.header, cost.instructions
        ));
    }
    out.push_str("  ; function body\n");
    push_instructions(function, &code.locations, &body, source, out);
    if listing.with_wrapper {
        out.push_str("  ; entry wrapper, called by the VM\n");
        let entry = code.entry_off.min(length);
        let wrapper = disassemble(code, listing.helpers, entry, length);
        push_instructions(function, &[], &wrapper, source, out);
    }
}

fn push_instructions(
    function: &CompiledFunction,
    locations: &[(u32, u32)],
    instructions: &[Decoded],
    source: &[&str],
    out: &mut String,
) {
    let mut targets: Vec<u64> = instructions
        .iter()
        .filter_map(|decoded| decoded.target)
        .filter(|target| instructions.iter().any(|d| d.offset == *target))
        .collect();
    targets.sort_unstable();
    targets.dedup();
    let label = |offset: u64| targets.binary_search(&offset).ok().map(|at| at + 1);
    let mut shown = None;
    for decoded in instructions {
        if let Some(number) = label(decoded.offset) {
            out.push_str(&format!("  L{number}:\n"));
        }
        let line = location_at(locations, decoded.offset).and_then(|ip| function.source_line(ip));
        if let Some(number) = line
            && shown != line
        {
            shown = line;
            if let Some(text) = source.get(number as usize - 1) {
                out.push_str(&format!("  ; {number} | {}\n", text.trim()));
            }
        }
        let line = line.map_or_else(|| "-".to_owned(), |line| line.to_string());
        let text = match decoded.target.and_then(label) {
            Some(number) => {
                let mnemonic = decoded.text.split(' ').next().unwrap_or_default();
                format!("{mnemonic} L{number}")
            }
            None => decoded.text.clone(),
        };
        let note = decoded
            .note
            .as_ref()
            .map_or_else(String::new, |note| format!("  ; {note}"));
        out.push_str(&format!(
            "    {:04x}  {line:>4}  {text}{note}\n",
            decoded.offset
        ));
    }
}

fn location_at(locations: &[(u32, u32)], offset: u64) -> Option<u32> {
    locations
        .iter()
        .take_while(|(start, _)| u64::from(*start) <= offset)
        .last()
        .map(|(_, ip)| *ip)
}

fn symbol_name(sym: AbsSym, helpers: &JitHelpers) -> String {
    match sym {
        AbsSym::Helper(index) => helpers
            .call_target_names
            .get(index as usize)
            .map_or_else(|| format!("helper#{index}"), |name| (*name).to_owned()),
        AbsSym::Literal(index) => format!("literal#{index}"),
        AbsSym::Shape(index) => format!("shape#{index}"),
        AbsSym::Native(index) => format!("native#{index}"),
        AbsSym::Epoch => "epoch".to_owned(),
    }
}

#[cfg(target_arch = "x86_64")]
fn disassemble(code: &CodeBytes, helpers: &JitHelpers, start: usize, end: usize) -> Vec<Decoded> {
    use iced_x86::{
        Decoder, DecoderOptions, FlowControl, Formatter, Instruction, IntelFormatter, Mnemonic,
        OpKind, Register,
    };

    let register = |register: Register| Location::Register(register.full_register() as usize);
    let slot = |instruction: &Instruction| {
        (instruction.memory_base() == Register::RSP && instruction.memory_index() == Register::None)
            .then(|| Location::Slot(instruction.memory_displacement64()))
    };
    let mut decoder = Decoder::with_ip(
        64,
        &code.bytes[start..end],
        start as u64,
        DecoderOptions::NONE,
    );
    let mut formatter = IntelFormatter::new();
    let options = formatter.options_mut();
    options.set_hex_prefix("0x");
    options.set_hex_suffix("");
    options.set_uppercase_hex(false);
    options.set_branch_leading_zeros(false);
    options.set_small_hex_numbers_in_decimal(true);
    let mut instruction = Instruction::default();
    let mut out = Vec::new();
    while decoder.can_decode() {
        decoder.decode_out(&mut instruction);
        let mut text = String::new();
        formatter.format(&instruction, &mut text);
        let (from, to) = (instruction.ip(), instruction.next_ip());
        let inside = |offset: u32| u64::from(offset) >= from && u64::from(offset) < to;
        let loaded = code
            .abs_relocs
            .iter()
            .find(|(offset, _)| inside(*offset))
            .map(|(_, sym)| symbol_name(*sym, helpers));
        let to_self = code.call_relocs.iter().any(|(offset, _)| inside(*offset));
        let flow = instruction.flow_control();
        let is_call = matches!(flow, FlowControl::Call | FlowControl::IndirectCall);
        let is_branch = matches!(
            flow,
            FlowControl::UnconditionalBranch | FlowControl::ConditionalBranch
        );
        let target = (is_branch && instruction.op0_kind() == OpKind::NearBranch64)
            .then(|| instruction.near_branch_target());
        let falls_through = !matches!(
            flow,
            FlowControl::UnconditionalBranch
                | FlowControl::IndirectBranch
                | FlowControl::Return
                | FlowControl::Exception
        );
        let compares = matches!(instruction.mnemonic(), Mnemonic::Cmp | Mnemonic::Test);
        let reads_target = matches!(
            instruction.mnemonic(),
            Mnemonic::Push | Mnemonic::Call | Mnemonic::Jmp
        );
        let destination = if compares || reads_target {
            None
        } else if instruction.op0_kind() == OpKind::Register {
            Some(register(instruction.op0_register()))
        } else if instruction.op0_kind() == OpKind::Memory {
            slot(&instruction)
        } else {
            None
        };
        let value = match &loaded {
            Some(name) => Value::Symbol(name.clone()),
            None if instruction.mnemonic() == Mnemonic::Mov
                && instruction.op1_kind() == OpKind::Register =>
            {
                Value::Copy(register(instruction.op1_register()))
            }
            None if instruction.mnemonic() == Mnemonic::Mov
                && instruction.op1_kind() == OpKind::Memory =>
            {
                slot(&instruction).map_or(Value::Unknown, Value::Copy)
            }
            None => Value::Unknown,
        };
        if let Some(name) = &loaded
            && let Some(comma) = text.rfind(',')
        {
            text.truncate(comma + 1);
            text.push_str(name);
        }
        if is_call && to_self {
            text = "call self".to_owned();
        }
        let through = (is_call && instruction.op0_kind() == OpKind::Register)
            .then(|| register(instruction.op0_register()));
        out.push(Decoded {
            offset: from,
            text,
            target,
            note: None,
            is_call,
            step: Step {
                offset: from,
                target,
                falls_through,
                is_call,
                through,
                write: destination.map(|location| (location, value)),
            },
        });
    }
    let is_padding = |decoded: &Decoded| {
        code.bytes[decoded.offset as usize..end]
            .iter()
            .all(|byte| *byte == 0)
    };
    while out.last().is_some_and(is_padding) {
        out.pop();
    }
    let steps: Vec<&Step> = out.iter().map(|decoded| &decoded.step).collect();
    let notes = annotate_calls(&steps);
    for (decoded, note) in out.iter_mut().zip(notes) {
        decoded.note = note;
    }
    out
}

#[cfg(not(target_arch = "x86_64"))]
fn disassemble(code: &CodeBytes, _helpers: &JitHelpers, start: usize, end: usize) -> Vec<Decoded> {
    code.bytes[start..end]
        .chunks(16)
        .enumerate()
        .map(|(index, chunk)| {
            let hex: Vec<String> = chunk.iter().map(|byte| format!("{byte:02x}")).collect();
            Decoded {
                offset: (start + index * 16) as u64,
                text: hex.join(" "),
                target: None,
                note: None,
                is_call: false,
                step: Step::opaque((start + index * 16) as u64),
            }
        })
        .collect()
}

fn host() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86-64, Intel syntax"
    } else {
        "this host, as raw bytes"
    }
}
