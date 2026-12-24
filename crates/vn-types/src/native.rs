use crate::{native_ctx::NativeCtx, vm_value::VmValue, NativeError, NativeFnResult};

pub type NativeFn = fn(&mut dyn NativeCtx, &[VmValue]) -> NativeOutcome;

const FAILED_TAG: u64 = u64::MAX - 1;

#[must_use]
#[repr(transparent)]
pub struct NativeOutcome(VmValue);

impl NativeOutcome {
    #[inline(always)]
    pub fn into_result(self) -> NativeFnResult {
        if self.0.raw_tag() == FAILED_TAG {
            return Err(self.into_error());
        }
        Ok(self.0)
    }

    #[cold]
    fn into_error(self) -> NativeError {
        let error = self.0.raw_payload() as *mut NativeError;
        *unsafe { Box::from_raw(error) }
    }

    #[cold]
    fn failed(error: NativeError) -> Self {
        let error = Box::into_raw(Box::new(error));
        Self(VmValue::from_raw_parts(FAILED_TAG, error as u64))
    }
}

impl From<NativeFnResult> for NativeOutcome {
    #[inline(always)]
    fn from(result: NativeFnResult) -> Self {
        match result {
            Ok(value) => Self(value),
            Err(error) => Self::failed(error),
        }
    }
}

#[macro_export]
macro_rules! native_fn {
    ($body:path) => {{
        let native: $crate::NativeFn = |ctx, args| $crate::NativeOutcome::from($body(ctx, args));
        native
    }};
}

#[derive(Copy, Clone)]
pub struct NativeCallee {
    pub func: NativeFn,
    pub mask: u64,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum EntryKind {
    Function,
    ClassDef,
    InstanceMethod,
    StaticMethod,
    InstanceGetter,
    StaticGetter,
    Constructor,
}

pub struct NativeOpEntry {
    pub module_id: &'static str,
    pub namespace_path: &'static str,
    pub symbol_name: &'static str,

    pub callee: NativeCallee,

    pub entry_kind: EntryKind,
    pub flags: u32,
    pub capability: &'static str,
}

impl NativeOpEntry {
    pub fn module_id(&self) -> &'static str {
        self.module_id
    }

    pub fn namespace_path(&self) -> &'static str {
        self.namespace_path
    }

    pub fn symbol_name(&self) -> &'static str {
        self.symbol_name
    }

    pub fn capability(&self) -> Option<&'static str> {
        (!self.capability.is_empty()).then_some(self.capability)
    }
}
