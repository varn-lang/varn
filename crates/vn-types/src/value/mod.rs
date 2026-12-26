mod alloc;
mod buffer;
mod channel;
mod class;
mod class_directory;
mod instance;
mod map;
mod module;
mod object;
mod ordered;
mod sendable;
mod shape;
mod slot_index;
mod variant;
pub use crate::native::NativeFn;
pub use alloc::{MapKey, MapRef, ObjRef, RuntimeString, SetRef, ValueMap, ValueSet};
pub use buffer::VmBuffer;
pub use channel::{endpoint_id, ChannelEndpoint, CHANNEL_CLOSED_CLASS, ENDPOINT_ID_FIELD};
pub use class::{find_method_with_owner, reserve_class_id, ClassObj};
pub use class_directory::{ClassDirectory, ClassEntry};
pub use instance::{InstanceData, InstanceRef, INST_CLASS_ID_OFF, INST_PAYLOAD_OFF};
pub use module::{FrozenExport, FrozenModuleObj, ModuleObj};
pub use object::{ObjData, OBJ_INLINE_LEN_OFF, OBJ_SHAPE_OFF, OBJ_VALUES_OFF};
pub use ordered::TableLayout;
pub use sendable::{SendEnumVariant, SendValue};
pub use shape::{root_shape, Shape, ShapeRef, SHAPE_ID_OFF};
pub use slot_index::SlotIndex;
use std::rc::Rc;
pub use variant::{
    variant_slot_off, VariantData, VariantDef, VariantRef, VARIANT_CLASS_ID_OFF, VARIANT_DEF_OFF,
    VARIANT_DEF_TAG_OFF, VARIANT_LEN_OFF, VARIANT_SLOTS_OFF,
};
pub use vn_core::RuntimeKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangeElem {
    Int,
    Char,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeData {
    pub start: i64,
    pub end: i64,
    pub inclusive: bool,
    pub step: i64,
    pub elem: RangeElem,
}

impl RangeData {
    pub fn int(start: i64, end: i64, inclusive: bool) -> Self {
        Self {
            start,
            end,
            inclusive,
            step: 1,
            elem: RangeElem::Int,
        }
    }

    fn span(&self) -> i128 {
        i128::from(self.end) + i128::from(self.inclusive) - i128::from(self.start)
    }

    pub fn count(&self) -> u128 {
        let span = self.span();
        if span <= 0 {
            0
        } else {
            let step = i128::from(self.step);
            ((span + step - 1) / step) as u128
        }
    }

    pub fn len(&self) -> Option<i64> {
        i64::try_from(self.count()).ok()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn nth(&self, i: i64) -> Option<i64> {
        let index = u128::try_from(i)
            .ok()
            .filter(|index| *index < self.count())?;
        i64::try_from(i128::from(self.start) + index as i128 * i128::from(self.step)).ok()
    }

    pub fn contains(&self, raw: i64) -> bool {
        let offset = i128::from(raw) - i128::from(self.start);
        offset >= 0 && offset < self.span() && offset % i128::from(self.step) == 0
    }

    pub fn char_of(raw: i64) -> char {
        u32::try_from(raw)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or('\0')
    }

    pub fn with_step(&self, step: i64) -> Self {
        Self {
            step,
            ..self.clone()
        }
    }
}

impl std::fmt::Display for RangeData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dots = if self.inclusive { "..=" } else { ".." };
        match self.elem {
            RangeElem::Int => write!(f, "{}{dots}{}", self.start, self.end)?,
            RangeElem::Char => write!(
                f,
                "{}{dots}{}",
                Self::char_of(self.start),
                Self::char_of(self.end)
            )?,
        }
        if self.step != 1 {
            write!(f, " step {}", self.step)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum BoundMethodTarget {
    Native {
        func: NativeFn,
        name: &'static str,
        mask: u64,
    },
    Vm {
        closure: crate::vm_value::VmValue,
        owner_class: Option<Rc<ClassObj>>,
    },
}

#[derive(Clone, Debug)]
pub struct BoundMethod {
    pub receiver: crate::vm_value::VmValue,
    pub target: BoundMethodTarget,
}
