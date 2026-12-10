use crate::{NativeError, NativeFnResult, VmValue};

pub trait Boundary {
    fn reify(&mut self, value: VmValue, desc: VmValue, witnesses: &[VmValue]) -> NativeFnResult;
    fn reify_in(
        &mut self,
        value: VmValue,
        desc: VmValue,
        receiver: VmValue,
        witnesses: &[VmValue],
    ) -> NativeFnResult;
    fn instantiate(
        &mut self,
        value: VmValue,
        desc: VmValue,
        receiver: VmValue,
        witnesses: &[VmValue],
    ) -> NativeFnResult;
    fn type_args(
        &mut self,
        receiver: VmValue,
        desc: VmValue,
        witnesses: &[VmValue],
    ) -> NativeFnResult;
    fn conform(&mut self, value: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult;
    fn fits(
        &mut self,
        value: VmValue,
        desc: &str,
        witnesses: &[VmValue],
    ) -> Result<bool, NativeError>;
    fn decode(&mut self, value: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult;
    fn parse_typed(&mut self, text: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult;
    fn verify_call(&mut self, callee: VmValue, args: &[VmValue]) -> Result<(), NativeError>;
    fn method_callee(&self, recv: VmValue, name: &str) -> VmValue;
    fn class_method(&self, class: VmValue, name: &str) -> VmValue;
    fn inherited(
        &mut self,
        home: VmValue,
        receiver: VmValue,
        name: &str,
        accessor: bool,
    ) -> NativeFnResult;
    fn meta(&mut self, target: VmValue, key: vn_core::MetaKey) -> NativeFnResult;
    fn copy(&mut self, value: VmValue) -> NativeFnResult;
}
