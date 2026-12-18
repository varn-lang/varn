use crate::vm_value::VmValue;
use bigdecimal::BigDecimal as Decimal;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum SendValue {
    Null,
    Bool(bool),
    Int(i64),
    U64(u64),
    Float(u64),
    F32(u32),
    Str(String),
    Bytes(Vec<u8>),
    Error {
        class: String,
        message: String,
        fields: Vec<(String, SendValue)>,
    },
    BigInt(num_bigint::BigInt),
    Decimal(Decimal),
    Char(char),
    Array(Vec<SendValue>),
    Object(Vec<(String, SendValue)>),
    Struct {
        module: String,
        name: String,
        fields: Vec<(String, SendValue)>,
    },
    Map(Vec<(SendValue, SendValue)>),
    Set(Vec<SendValue>),
    Endpoint(super::ChannelEndpoint, u64),
    EnumVariant(Box<SendEnumVariant>),
    Typed {
        classes: Vec<(String, String)>,
        desc: String,
        inner: Box<SendValue>,
    },
}

#[derive(Clone, Debug)]
pub struct SendEnumVariant {
    pub enum_module: String,
    pub enum_name: String,
    pub variant_name: String,
    pub variant_tag: i64,
    pub shared: usize,
    pub plain: bool,
    pub fields: Vec<String>,
    pub slots: Vec<SendValue>,
}

impl SendValue {
    pub fn error(class: impl Into<String>, message: impl Into<String>) -> Self {
        SendValue::Error {
            class: class.into(),
            message: message.into(),
            fields: Vec::new(),
        }
    }

    pub fn from_native_error(e: &crate::NativeError) -> Self {
        let Some(info) = e.std.as_ref() else {
            return Self::error(e.kind.name(), e.message.clone());
        };
        let mut fields = vec![(
            vn_core::ErrorField::Code.name().to_string(),
            SendValue::Str(info.class.code().to_string()),
        )];
        for (field, value) in &info.fields {
            let value = match value {
                crate::ErrorValue::Str(text) => SendValue::Str(text.clone()),
                crate::ErrorValue::Int(n) => SendValue::Int(*n),
            };
            fields.push((field.name().to_string(), value));
        }
        SendValue::Error {
            class: info.class.name().to_string(),
            message: e.message.clone(),
            fields,
        }
    }

    pub fn error_value(ctx: &mut dyn crate::NativeCtx, class: &str, message: &str) -> VmValue {
        let message_nv = ctx.alloc_str(message);
        match Self::alloc_error(ctx, class, message_nv) {
            Some(instance) => instance,
            None => message_nv,
        }
    }

    fn alloc_error(
        ctx: &mut dyn crate::NativeCtx,
        class: &str,
        message_nv: VmValue,
    ) -> Option<VmValue> {
        let instance = ctx
            .alloc_instance(class)
            .or_else(|| ctx.alloc_instance(vn_core::RuntimeErrorKind::Error.name()))?;
        ctx.set_field(instance, vn_core::MemberKey::Message.name(), message_nv);
        let name_nv = ctx.alloc_str(class);
        ctx.set_field(instance, vn_core::MemberKey::Name.name(), name_nv);
        Some(instance)
    }

    pub fn to_value_ctx(&self, ctx: &mut dyn crate::NativeCtx) -> Result<VmValue, String> {
        Ok(match self {
            SendValue::Null => ctx.null_val(),
            SendValue::Bool(b) => ctx.bool_val(*b),
            SendValue::Int(n) => ctx.int_val(*n),
            SendValue::U64(n) => VmValue::from_u64(*n),
            SendValue::Float(bits) => VmValue::from_f64(f64::from_bits(*bits)),
            SendValue::F32(bits) => VmValue::from_f32(f32::from_bits(*bits)),
            SendValue::Str(s) => ctx.alloc_str(s),
            SendValue::Bytes(b) => ctx.alloc_buffer_from_bytes(b),
            SendValue::Error {
                class,
                message,
                fields,
            } => {
                let message_nv = ctx.alloc_str(message);
                let Some(inst) = Self::alloc_error(ctx, class, message_nv) else {
                    return Ok(message_nv);
                };
                for (key, value) in fields {
                    let value_nv = value.to_value_ctx(ctx)?;
                    ctx.set_field(inst, key, value_nv);
                }
                inst
            }
            SendValue::BigInt(b) => ctx.alloc_bigint(b.clone()),
            SendValue::Decimal(d) => ctx.alloc_decimal(d.clone()),
            SendValue::Char(c) => VmValue::from_char(*c),
            SendValue::Array(items) => {
                let mut vm_items = Vec::with_capacity(items.len());
                for item in items {
                    vm_items.push(item.to_value_ctx(ctx)?);
                }
                ctx.alloc_array_inferred(vm_items)
            }
            SendValue::Object(fields) => {
                let obj = ctx.alloc_object();
                for (k, v) in fields {
                    let val_nv = v.to_value_ctx(ctx)?;
                    ctx.set_field(obj, k, val_nv);
                }
                obj
            }
            SendValue::Struct {
                module,
                name,
                fields,
            } => {
                let class_id = ctx.find_class_id(module, name).ok_or_else(|| {
                    format!("struct '{name}' of module '{module}' is not defined in this isolate")
                })?;
                let instance = ctx.alloc_instance_of(class_id).ok_or_else(|| {
                    format!("struct '{name}' of module '{module}' cannot be instantiated")
                })?;
                for (key, value) in fields {
                    let value_nv = value.to_value_ctx(ctx)?;
                    ctx.set_field(instance, key, value_nv);
                }
                instance
            }
            SendValue::Map(entries) => {
                let mut pairs = Vec::with_capacity(entries.len());
                for (k, v) in entries {
                    let k_nv = k.to_value_ctx(ctx)?;
                    let v_nv = v.to_value_ctx(ctx)?;
                    pairs.push((k_nv, v_nv));
                }
                ctx.alloc_map(pairs)
            }
            SendValue::Set(items) => {
                let mut vm_items = Vec::with_capacity(items.len());
                for item in items {
                    vm_items.push(item.to_value_ctx(ctx)?);
                }
                ctx.alloc_set(vm_items)
            }
            SendValue::Endpoint(end, id) => end.alloc(ctx, *id).unwrap_or(VmValue::null()),
            SendValue::Typed {
                classes,
                desc,
                inner,
            } => {
                let value = inner.to_value_ctx(ctx)?;
                if let Some(boundary) = ctx.boundary_mut() {
                    boundary.adopt_type(value, classes, desc);
                }
                value
            }
            SendValue::EnumVariant(ev) => {
                let enum_class_id = if ev.enum_module.is_empty() {
                    None
                } else {
                    Some(
                        ctx.find_class_id(&ev.enum_module, &ev.enum_name)
                            .ok_or_else(|| {
                                format!(
                                    "enum '{}' of module '{}' is not defined in this isolate",
                                    ev.enum_name, ev.enum_module
                                )
                            })?,
                    )
                };
                let mut slots = Vec::with_capacity(ev.slots.len());
                for slot in &ev.slots {
                    slots.push(slot.to_value_ctx(ctx)?);
                }
                let def = Arc::new(crate::value::VariantDef {
                    enum_name: Arc::from(ev.enum_name.as_str()),
                    variant_name: Arc::from(ev.variant_name.as_str()),
                    tag: ev.variant_tag,
                    shared: ev.shared,
                    plain: ev.plain,
                    fields: ev.fields.iter().map(|f| Arc::from(f.as_str())).collect(),
                });
                ctx.alloc_enum_variant(crate::value::EnumVariantData {
                    enum_class_id,
                    def,
                    slots,
                })
            }
        })
    }
}
