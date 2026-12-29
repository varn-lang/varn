use super::*;

impl Boundary for ExecCtx {
    fn copy(&mut self, value: VmValue) -> vn_types::NativeOutcome {
        crate::exec::props::copy_value(value, &mut self.heap)
            .map_err(|error| NativeError::type_error(error.to_string()))
            .into()
    }

    fn meta(&mut self, target: VmValue, key: vn_core::MetaKey) -> NativeFnResult {
        crate::exec::props::meta::resolve_meta(target, key, &mut self.heap)
            .map_err(|error| NativeError::type_error(error.to_string()))
    }

    fn reify(&mut self, value: VmValue, desc: VmValue) -> NativeFnResult {
        crate::exec::conform::reify(&self.heap, self.jit.stack_floor, value, desc)
    }

    fn reify_in(&mut self, value: VmValue, desc: VmValue, sources: [VmValue; 2]) -> NativeFnResult {
        crate::exec::reified::reify_in(&self.heap, value, desc, sources)
    }

    fn close_type(&mut self, desc: VmValue, sources: [VmValue; 2]) -> Result<String, NativeError> {
        crate::exec::reified::close(&self.heap, desc, sources)
    }

    fn merge_type_args(&mut self, outer: VmValue, own: VmValue) -> NativeFnResult {
        crate::exec::reified::merge_type_args(&self.heap, outer, own)
    }

    fn stamp(&mut self, value: VmValue, token: VmValue) -> NativeFnResult {
        let value = crate::exec::reified::apart(&mut self.heap, value);
        crate::exec::reified::stamp(&self.heap, value, token)
    }

    fn adopt_type(&mut self, value: VmValue, desc: &str) {
        crate::exec::reified::adopt(&self.heap, value, desc);
    }

    fn type_args(&mut self, sources: [VmValue; 2], desc: VmValue) -> NativeFnResult {
        crate::exec::reified::type_args(&self.heap, sources, desc)
    }

    fn conform(&mut self, value: VmValue, desc: &str) -> NativeFnResult {
        crate::exec::conform::conform(&mut self.heap, self.jit.stack_floor, value, desc)
    }

    fn fits(&mut self, value: VmValue, desc: &str) -> Result<bool, NativeError> {
        crate::exec::conform::fits(&self.heap, self.jit.stack_floor, value, desc)
    }

    fn fits_token(&mut self, value: VmValue, token: VmValue) -> Result<bool, NativeError> {
        crate::exec::conform::fits_token(&self.heap, self.jit.stack_floor, value, token)
    }

    fn decode(&mut self, value: VmValue, desc: &str) -> NativeFnResult {
        crate::exec::conform::decode(&mut self.heap, self.jit.stack_floor, value, desc)
    }

    fn parse_typed(&mut self, text: VmValue, desc: &str) -> NativeFnResult {
        crate::exec::conform::parse_typed(self, text, desc)
    }

    fn parse_csv_typed(
        &mut self,
        text: VmValue,
        syntax: vn_types::str_util::CsvSyntax,
        desc: &str,
    ) -> NativeFnResult {
        crate::exec::ctx_csv::parse_into(self, text, syntax, desc)
    }

    fn verify_call(&mut self, callee: VmValue, args: &[VmValue]) -> Result<(), NativeError> {
        verify_call(self, callee, args)
    }

    fn method_callee(&self, recv: VmValue, name: &str) -> VmValue {
        method_callee(self, recv, name)
    }

    fn class_method(&self, class: VmValue, name: &str) -> VmValue {
        class_method(self, class, name)
    }

    fn inherited(
        &mut self,
        home: VmValue,
        receiver: VmValue,
        name: &str,
        accessor: bool,
    ) -> NativeFnResult {
        let parent = match self.heap.heap_ref(home).and_then(|at| self.heap.get(at)) {
            Some(HeapObj::Class(class)) => class.superclass.borrow().clone(),
            Some(
                HeapObj::Str(..)
                | HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_),
            )
            | None => None,
        };
        let found = parent.as_ref().and_then(|class| {
            if accessor {
                class.find_accessor(vn_core::AccessorKind::Get, name)
            } else {
                class.find_method(name)
            }
        });
        match found {
            Some(member) => Ok(crate::exec::props::bind_method_to_receiver(
                &mut self.heap,
                receiver,
                member,
                parent,
            )),
            None => Err(NativeError::rethrow(
                vn_core::RuntimeErrorKind::TypeError,
                format!("super: the parent class has no member '{name}'"),
                None,
            )),
        }
    }
}
