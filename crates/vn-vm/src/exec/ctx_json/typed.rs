use super::fast::{leading, FastJsonParser, Run};
use super::*;
use vn_core::type_desc::FieldDesc;
use vn_core::TypeDesc;

impl ExecCtx {
    pub(crate) fn json_parse_typed(&mut self, text: &str, desc: &TypeDesc) -> Option<VmValue> {
        let mut parser = FastJsonParser::new(self, text);
        let value = parser.parse_typed(desc)?;
        parser.skip_whitespace();
        (parser.at_end()).then_some(value)
    }
}

impl FastJsonParser<'_, '_> {
    fn parse_typed(&mut self, desc: &TypeDesc) -> Option<VmValue> {
        match desc.peeled() {
            TypeDesc::Any => self.parse_value(),
            TypeDesc::Num(vn_core::NumKind::Int(vn_core::IntKind::U64)) => {
                let value = self.parse_scalar_number()?;
                crate::exec::decode::to_u64(&self.ctx.heap, value)
            }
            TypeDesc::BigInt => {
                let value = self.parse_scalar_number()?;
                if value.is_int() {
                    Some(self.ctx.heap.alloc_bigint(value.as_int().into()))
                } else {
                    self.ctx.heap.bigint_of(value).map(|_| value)
                }
            }
            TypeDesc::Decimal => {
                let decimal = self.number_text()?.parse().ok()?;
                Some(self.ctx.heap.alloc_decimal(decimal))
            }
            TypeDesc::Num(vn_core::NumKind::Int(width)) => self
                .parse_scalar_number()
                .filter(|v| v.is_int() && width.contains(i128::from(v.as_int()))),
            TypeDesc::Num(vn_core::NumKind::Float(width)) => {
                self.parse_scalar_number().and_then(|v| {
                    if v.is_f64() {
                        Some(vn_types::vm_value::float_of_width(*width, v.as_f64()))
                    } else if v.is_int() {
                        Some(vn_types::vm_value::float_of_width(
                            *width,
                            v.as_int() as f64,
                        ))
                    } else {
                        None
                    }
                })
            }
            TypeDesc::Bool => match self.peek()? {
                b't' => self.parse_true(),
                b'f' => self.parse_false(),
                _ => None,
            },
            TypeDesc::Str => match self.peek()? {
                b'"' => self.parse_string(),
                _ => None,
            },
            TypeDesc::Nullable(inner) => match self.peek()? {
                b'n' => self.parse_null(),
                _ => self.parse_typed(inner),
            },
            TypeDesc::Array(inner) => self.nested(|parser| parser.parse_typed_array(desc, inner)),
            TypeDesc::Object(fields) => {
                self.nested(|parser| parser.parse_typed_object(desc, fields))
            }
            TypeDesc::Literal(_)
            | TypeDesc::Unique { .. }
            | TypeDesc::Char
            | TypeDesc::Bytes
            | TypeDesc::Callable { .. }
            | TypeDesc::Handle { .. }
            | TypeDesc::Kind(_)
            | TypeDesc::Tuple(_)
            | TypeDesc::Map(..)
            | TypeDesc::Set(_)
            | TypeDesc::Class { .. }
            | TypeDesc::Enum { .. }
            | TypeDesc::Args { .. }
            | TypeDesc::Null
            | TypeDesc::Union(_)
            | TypeDesc::Enclosing { .. }
            | TypeDesc::Param { .. }
            | TypeDesc::Interface { .. }
            | TypeDesc::Instance(_) => None,
        }
    }

    fn parse_scalar_number(&mut self) -> Option<VmValue> {
        match self.peek()? {
            b'0'..=b'9' | b'-' => self.parse_number(),
            _ => None,
        }
    }

    fn born_array(&mut self, desc: &TypeDesc, items: Vec<VmValue>) -> VmValue {
        let array = self.ctx.alloc_array_inferred(items);
        self.ctx.born(array, desc);
        array
    }

    fn parse_typed_array(&mut self, desc: &TypeDesc, inner: &TypeDesc) -> Option<VmValue> {
        if self.peek()? != b'[' {
            return None;
        }
        self.advance(1);
        let mut items = Vec::new();
        let mut after_comma = false;
        loop {
            self.skip_whitespace();
            if !after_comma && self.peek_raw()? == b']' {
                self.advance(1);
                return Some(self.born_array(desc, items));
            }
            items.push(self.parse_typed(inner)?);
            self.skip_whitespace();
            match self.peek_raw()? {
                b',' => {
                    self.advance(1);
                    after_comma = true;
                }
                b']' => {
                    self.advance(1);
                    return Some(self.born_array(desc, items));
                }
                _ => return None,
            }
        }
    }

    fn parse_typed_object(&mut self, desc: &TypeDesc, fields: &[FieldDesc]) -> Option<VmValue> {
        if self.peek()? != b'{' || fields.len() > INLINE_FIELDS {
            return None;
        }
        self.advance(1);
        let mut slots = [VmValue::null(); INLINE_FIELDS];
        let declared = self.ctx.declared_object(desc, fields)?;
        let run = self.read_expected(
            &mut slots[..fields.len()],
            |_, at, rest| leading(rest, declared.tokens[at].as_deref()),
            |parser, at| parser.parse_typed(&fields[at].ty),
        )?;
        let (mut expected, mut after_value) = match run {
            Run::Closed => {
                return Some(
                    self.ctx
                        .heap
                        .alloc_object_with_shape_slice(&declared.shape, &slots[..fields.len()]),
                );
            }
            Run::BeforeKey(matched) => (matched, false),
            Run::AfterValue(matched) => (matched, true),
        };
        let mut present: u64 = (1 << expected) - 1;
        self.skip_whitespace();
        if self.peek_raw()? == b'}' && (after_value || expected == 0) {
            self.advance(1);
        } else {
            loop {
                if after_value {
                    after_value = false;
                    match self.peek_raw()? {
                        b',' => self.advance(1),
                        _ => return None,
                    }
                }
                self.skip_whitespace();
                if self.peek_raw()? != b'"' {
                    return None;
                }
                let key = self.read_string_text()?;
                let at = match fields.get(expected) {
                    Some(field) if field.name == *key => expected,
                    Some(_) | None => fields.iter().position(|field| field.name == *key)?,
                };
                if present & (1 << at) != 0 {
                    return None;
                }
                self.skip_whitespace();
                if self.peek_raw()? != b':' {
                    return None;
                }
                self.advance(1);
                slots[at] = self.parse_typed(&fields[at].ty)?;
                present |= 1 << at;
                expected = at + 1;
                self.skip_whitespace();
                match self.peek_raw()? {
                    b',' => self.advance(1),
                    b'}' => {
                        self.advance(1);
                        break;
                    }
                    _ => return None,
                }
            }
        }
        for (index, field) in fields.iter().enumerate() {
            let absent_allowed =
                field.optional || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any);
            if present & (1 << index) == 0 && !absent_allowed {
                return None;
            }
        }
        Some(
            self.ctx
                .heap
                .alloc_object_with_shape_slice(&declared.shape, &slots[..fields.len()]),
        )
    }
}

impl ExecCtx {
    pub(crate) fn declared_object(
        &mut self,
        desc: &TypeDesc,
        fields: &[FieldDesc],
    ) -> Option<std::rc::Rc<DeclaredObject>> {
        let key = desc as *const TypeDesc as usize;
        if let Some(declared) = self.declared_objects.get(&key) {
            return Some(std::rc::Rc::clone(declared));
        }
        let pairs: Vec<(std::sync::Arc<str>, VmValue)> = fields
            .iter()
            .map(|field| (std::sync::Arc::from(field.name.as_str()), VmValue::null()))
            .collect();
        let probe = self.heap.alloc_object_pairs(pairs);
        let shape = self.get_object_shape(probe)?;
        if shape.class.is_some() || shape.ordered_names().len() != fields.len() {
            return None;
        }
        let declared = std::rc::Rc::new(DeclaredObject {
            tokens: fields.iter().map(|field| key_token(&field.name)).collect(),
            shape,
        });
        self.declared_objects
            .insert(key, std::rc::Rc::clone(&declared));
        Some(declared)
    }
}
