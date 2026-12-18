use super::parse::{canonical_number, parse_cell_value, plain_whole, read_rows, Number};
use crate::exec::conform::{decode, mismatch, parse_descriptor};
use crate::exec::ExecCtx;
use std::rc::Rc;
use vn_core::type_desc::FieldDesc;
use vn_core::{FloatKind, IntKind, NumKind, StdErrorClass, TypeDesc};
use vn_types::str_util::CsvSyntax;
use vn_types::value::Shape;
use vn_types::{NativeError, NativeFnResult, VmValue};

pub(crate) fn parse_into(
    ctx: &mut ExecCtx,
    text: VmValue,
    syntax: CsvSyntax,
    desc: &str,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let source = ctx
        .heap
        .str_val(text)
        .ok_or_else(|| mismatch("parse: expected a string".to_string()))?;
    let descriptor = parse_descriptor(desc)?;
    let row = if let TypeDesc::Array(row) = &*descriptor {
        Some(&**row)
    } else {
        None
    };
    let rows = read_rows(ctx, &source, syntax, row)
        .map_err(|e| NativeError::std(StdErrorClass::Parse, e))?;
    if rows.proven {
        ctx.born(rows.value, &descriptor);
        return Ok(rows.value);
    }
    decode(
        &mut ctx.heap,
        ctx.jit.stack_floor,
        rows.value,
        desc,
        witnesses,
    )
}

#[derive(Clone, Copy)]
enum Cell {
    Text,
    Int(IntKind),
    Float(FloatKind),
    Bool,
    Decimal,
    BigInt,
    Any,
    Inferred,
}

#[derive(Clone, Copy)]
pub(super) struct CellRead {
    cell: Cell,
    nullable: bool,
}

impl CellRead {
    const INFERRED: CellRead = CellRead {
        cell: Cell::Inferred,
        nullable: false,
    };

    fn of(desc: &TypeDesc) -> CellRead {
        let cell = match desc.peeled() {
            TypeDesc::Nullable(inner) => {
                return CellRead {
                    nullable: true,
                    ..CellRead::of(inner)
                }
            }
            TypeDesc::Str => Cell::Text,
            TypeDesc::Num(NumKind::Int(width)) => Cell::Int(*width),
            TypeDesc::Num(NumKind::Float(width)) => Cell::Float(*width),
            TypeDesc::Bool => Cell::Bool,
            TypeDesc::Decimal => Cell::Decimal,
            TypeDesc::BigInt => Cell::BigInt,
            TypeDesc::Any | TypeDesc::Erased => Cell::Any,
            TypeDesc::Literal(_)
            | TypeDesc::Unique { .. }
            | TypeDesc::Char
            | TypeDesc::Bytes
            | TypeDesc::Callable { .. }
            | TypeDesc::Handle { .. }
            | TypeDesc::Kind(_)
            | TypeDesc::Array(_)
            | TypeDesc::Map(..)
            | TypeDesc::Set(_)
            | TypeDesc::Tuple(_)
            | TypeDesc::Class { .. }
            | TypeDesc::Enum { .. }
            | TypeDesc::Null
            | TypeDesc::Union(_)
            | TypeDesc::Args { .. }
            | TypeDesc::Object(_)
            | TypeDesc::Interface { .. }
            | TypeDesc::Enclosing { .. }
            | TypeDesc::Param { .. }
            | TypeDesc::Instance(_) => Cell::Inferred,
        };
        CellRead {
            cell,
            nullable: false,
        }
    }

    pub(super) fn positional(row: Option<&TypeDesc>, column: usize) -> CellRead {
        match row {
            Some(TypeDesc::Array(element)) => CellRead::of(element),
            Some(TypeDesc::Tuple(slots)) => {
                slots.get(column).map_or(CellRead::INFERRED, CellRead::of)
            }
            Some(_) | None => CellRead::INFERRED,
        }
    }

    fn proves(self) -> bool {
        !matches!(self.cell, Cell::Inferred)
    }

    pub(super) fn read(self, ctx: &mut ExecCtx, text: &str) -> (VmValue, bool) {
        let is_text = matches!(self.cell, Cell::Text);
        if self.nullable && (text.is_empty() || (!is_text && text == "null")) {
            return (VmValue::null(), true);
        }
        let digits = text.strip_prefix('-').unwrap_or(text);
        let fitted = match self.cell {
            Cell::Text => Some(ctx.heap.alloc_str_dynamic(text)),
            Cell::Any => Some(parse_cell_value(ctx, text)),
            Cell::Inferred => None,
            Cell::Int(IntKind::U64) => plain_whole(text)
                .then(|| text.parse().ok())
                .flatten()
                .map(VmValue::from_u64),
            Cell::Int(width) => match canonical_number(text) {
                Some(Number::Int(n)) if width.contains(i128::from(n)) => Some(VmValue::from_int(n)),
                Some(Number::Int(_) | Number::Float(_)) | None => None,
            },
            Cell::Float(width) => canonical_number(text).map(|number| {
                VmValue::from_f64(width.round(match number {
                    Number::Int(n) => n as f64,
                    Number::Float(f) => f,
                }))
            }),
            Cell::Bool => match text {
                "true" => Some(VmValue::bool_true()),
                "false" => Some(VmValue::bool_false()),
                _ => None,
            },
            Cell::Decimal => canonical_number(text)
                .and_then(|_| text.parse().ok())
                .map(|decimal| ctx.heap.alloc_decimal(decimal)),
            Cell::BigInt => plain_whole(digits)
                .then(|| text.parse().ok())
                .flatten()
                .map(|n| ctx.heap.alloc_bigint(n)),
        };
        match fitted {
            Some(value) => (value, true),
            None => (parse_cell_value(ctx, text), false),
        }
    }
}

struct Record {
    shape: Rc<Shape>,
    slots: Vec<usize>,
    width: usize,
}

pub(super) struct Columns {
    reads: Vec<CellRead>,
    record: Option<Record>,
}

impl Columns {
    pub(super) fn of<S: AsRef<str>>(
        ctx: &mut ExecCtx,
        row: Option<&TypeDesc>,
        header: &[S],
    ) -> Columns {
        match row {
            Some(desc @ TypeDesc::Object(fields)) => Columns::record_of(ctx, desc, fields, header),
            Some(TypeDesc::Map(_, value)) => Columns {
                reads: vec![CellRead::of(value); header.len()],
                record: None,
            },
            Some(_) | None => Columns {
                reads: vec![CellRead::INFERRED; header.len()],
                record: None,
            },
        }
    }

    fn record_of<S: AsRef<str>>(
        ctx: &mut ExecCtx,
        desc: &TypeDesc,
        fields: &[FieldDesc],
        header: &[S],
    ) -> Columns {
        let slots: Vec<Option<usize>> = header
            .iter()
            .map(|name| fields.iter().position(|field| field.name == name.as_ref()))
            .collect();
        let reads: Vec<CellRead> = slots
            .iter()
            .map(|slot| slot.map_or(CellRead::INFERRED, |at| CellRead::of(&fields[at].ty)))
            .collect();
        let covered = fields.iter().enumerate().all(|(at, field)| {
            slots.contains(&Some(at))
                || field.optional
                || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any)
        });
        let slots: Option<Vec<usize>> = slots.into_iter().collect();
        let record = match slots {
            Some(slots) if covered && reads.iter().all(|read| read.proves()) => {
                ctx.declared_object(desc, fields).map(|declared| Record {
                    shape: Rc::clone(&declared.shape),
                    slots,
                    width: fields.len(),
                })
            }
            Some(_) | None => None,
        };
        Columns { reads, record }
    }

    pub(super) fn record(&self) -> Option<&Rc<Shape>> {
        self.record.as_ref().map(|record| &record.shape)
    }

    pub(super) fn width(&self, columns: usize) -> usize {
        self.record.as_ref().map_or(columns, |record| record.width)
    }

    pub(super) fn slot(&self, column: usize) -> usize {
        self.record
            .as_ref()
            .map_or(column, |record| record.slots[column])
    }

    pub(super) fn read(&self, column: usize) -> CellRead {
        self.reads[column]
    }
}
