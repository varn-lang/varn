use crate::{NativeError, NativeFnResult, VmValue};

pub trait Boundary {
    fn reify(&mut self, value: VmValue, desc: VmValue) -> NativeFnResult;
    fn reify_in(&mut self, value: VmValue, desc: VmValue, sources: [VmValue; 2]) -> NativeFnResult;
    fn close_type(&mut self, desc: VmValue, sources: [VmValue; 2]) -> Result<String, NativeError>;
    fn stamp(&mut self, value: VmValue, token: VmValue) -> NativeFnResult;
    fn merge_type_args(&mut self, outer: VmValue, own: VmValue) -> NativeFnResult;
    fn adopt_type(&mut self, value: VmValue, desc: &str);
    fn type_args(&mut self, sources: [VmValue; 2], desc: VmValue) -> NativeFnResult;
    fn conform(&mut self, value: VmValue, desc: &str) -> NativeFnResult;
    fn fits(&mut self, value: VmValue, desc: &str) -> Result<bool, NativeError>;
    fn fits_token(&mut self, value: VmValue, token: VmValue) -> Result<bool, NativeError>;
    fn decode(&mut self, value: VmValue, desc: &str) -> NativeFnResult;
    fn parse_typed(&mut self, text: VmValue, desc: &str) -> NativeFnResult;
    fn parse_csv_typed(
        &mut self,
        text: VmValue,
        syntax: crate::str_util::CsvSyntax,
        desc: &str,
    ) -> NativeFnResult;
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
    fn copy(&mut self, value: VmValue) -> crate::NativeOutcome;
}
