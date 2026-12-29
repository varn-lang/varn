use super::CellSpace;
use vn_types::{HeapRef, VmValue};

pub(crate) struct NativeArgs {
    outer: *const NativeArgs,
    args: *const [VmValue],
}

pub(crate) struct NativeScope {
    was_native: bool,
    roots_len: usize,
}

impl CellSpace {
    #[inline(always)]
    pub(crate) fn enter_native(&mut self) -> NativeScope {
        let scope = NativeScope {
            was_native: self.native,
            roots_len: self.native_roots.len(),
        };
        self.native = true;
        scope
    }

    pub(crate) fn pin(&mut self, value: Option<HeapRef>) -> NativeScope {
        let scope = NativeScope {
            was_native: self.native,
            roots_len: self.native_roots.len(),
        };
        self.native_roots.extend(value);
        scope
    }

    #[inline(always)]
    pub(crate) fn exit_native(&mut self, scope: NativeScope) {
        self.native = scope.was_native;
        self.native_roots.truncate(scope.roots_len);
    }

    pub(crate) fn suspend_native(&mut self) -> bool {
        std::mem::replace(&mut self.native, false)
    }

    pub(crate) fn resume(&mut self, was_native: bool, result: Option<HeapRef>) {
        self.native = was_native;
        if let (true, Some(r)) = (was_native, result) {
            self.native_roots.push(r);
        }
    }

    #[inline(always)]
    pub(crate) fn given(&self, args: &[VmValue]) -> NativeArgs {
        NativeArgs {
            outer: self.native_args,
            args,
        }
    }

    #[inline(always)]
    pub(crate) fn lend(&mut self, args: &NativeArgs) {
        self.native_args = args;
    }

    #[inline(always)]
    pub(crate) fn take_back(&mut self, args: &NativeArgs) {
        self.native_args = args.outer;
    }

    pub(crate) fn native_roots(&self) -> impl Iterator<Item = HeapRef> + '_ {
        let mut next = self.native_args;
        let lent = std::iter::from_fn(move || {
            let held = unsafe { next.as_ref() }?;
            next = held.outer;
            Some(unsafe { &*held.args })
        });
        let lent = lent
            .flatten()
            .filter(|value| value.is_heap())
            .map(|value| value.as_heap());
        self.native_roots.iter().copied().chain(lent)
    }
}
