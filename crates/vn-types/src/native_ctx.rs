use std::borrow::Cow;
use std::rc::Rc;

use crate::native::NativeFn;
use crate::resource::ResourceStore;
use crate::value::SendValue;
use crate::vm_value::VmValue;
use crate::ClassObj;

pub trait NativeCtx: crate::Buffers {
    fn null_val(&self) -> VmValue {
        VmValue::null()
    }
    fn bool_val(&self, b: bool) -> VmValue {
        VmValue::from_bool(b)
    }
    fn int_val(&mut self, n: i64) -> VmValue {
        VmValue::from_int(n)
    }

    fn is_int(&self, v: VmValue) -> bool {
        v.is_int()
    }

    fn as_int(&self, v: VmValue) -> i64 {
        v.int_or_zero()
    }

    fn to_f64(&self, v: VmValue) -> f64 {
        v.widened_f64()
    }

    fn write_stdout(&mut self, text: &str) -> std::io::Result<()> {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    fn alloc_str(&mut self, s: &str) -> VmValue;
    fn alloc_str_owned(&mut self, s: String) -> VmValue;
    fn alloc_array(&mut self, storage: vn_core::ArrayStorage, items: Vec<VmValue>) -> VmValue;
    fn alloc_array_filled(&mut self, len: usize, value: VmValue) -> VmValue {
        self.alloc_array_inferred(vec![value; len])
    }
    fn alloc_array_inferred(&mut self, items: Vec<VmValue>) -> VmValue;
    fn alloc_tuple(&mut self, items: Vec<VmValue>) -> VmValue;
    fn alloc_object(&mut self) -> VmValue;
    fn alloc_bigint(&mut self, value: num_bigint::BigInt) -> VmValue;
    fn alloc_decimal(&mut self, value: bigdecimal::BigDecimal) -> VmValue;
    fn alloc_map(&mut self, entries: Vec<(VmValue, VmValue)>) -> VmValue;
    fn alloc_set(&mut self, items: Vec<VmValue>) -> VmValue;
    fn alloc_enum_variant(&mut self, data: crate::value::EnumVariantData) -> VmValue;
    fn alloc_bound_native(
        &mut self,
        receiver: VmValue,
        func: NativeFn,
        name: &'static str,
        mask: u64,
    ) -> VmValue;
    fn alloc_object_with_shape(
        &mut self,
        _shape: &Rc<crate::value::Shape>,
        _values: Vec<VmValue>,
    ) -> VmValue {
        self.alloc_object()
    }
    fn enum_variant(
        &mut self,
        _module: &'static str,
        _enum_name: &'static str,
        _variant: &'static str,
        _payload: &[VmValue],
    ) -> Result<VmValue, String> {
        Err("this context cannot build enum values".to_string())
    }
    fn enum_variant_name(&self, _value: VmValue) -> Option<std::sync::Arc<str>> {
        None
    }
    fn alloc_range(&mut self, start: i64, end: i64, inclusive: bool) -> VmValue;
    fn alloc_fn(&mut self, f: NativeFn, name: &'static str, mask: u64) -> VmValue;
    fn alloc_class(&mut self, class: Rc<ClassObj>) -> VmValue;

    fn boundary(&self) -> Option<&dyn crate::Boundary> {
        None
    }

    fn boundary_mut(&mut self) -> Option<&mut dyn crate::Boundary> {
        None
    }

    fn char_at(&self, _text: VmValue, _index: i64) -> VmValue {
        VmValue::null()
    }

    fn is_string(&self, v: VmValue) -> bool;
    fn is_array(&self, v: VmValue) -> bool;
    fn is_tuple(&self, _v: VmValue) -> bool {
        false
    }

    fn is_object(&self, _v: VmValue) -> bool {
        false
    }
    fn is_null(&self, v: VmValue) -> bool {
        v.is_null()
    }
    fn str_repr(&self, v: VmValue) -> String;
    fn str_repr_borrowed<'a>(&'a self, v: VmValue) -> Cow<'a, str> {
        Cow::Owned(self.str_repr(v))
    }
    fn str_owned(&self, v: VmValue) -> Option<String>;

    fn str_shared(&self, v: VmValue) -> Option<std::sync::Arc<str>> {
        self.str_owned(v).map(std::sync::Arc::from)
    }

    fn str_shared_cached(&self, v: VmValue) -> Option<(std::sync::Arc<str>, bool)> {
        let shared = self.str_shared(v)?;
        let ascii = shared.is_ascii();
        Some((shared, ascii))
    }

    fn str_sub(&mut self, base: &crate::marshal::VnStr, start: usize, len: usize) -> VmValue {
        let s = base.as_str();
        let start = start.min(s.len());
        let len = len.min(s.len() - start);
        debug_assert!(s.is_char_boundary(start));
        debug_assert!(s.is_char_boundary(start + len));
        self.alloc_str(&s[start..start + len])
    }

    fn str_is_ascii(&self, v: VmValue) -> bool {
        self.str_repr_borrowed(v).is_ascii()
    }

    fn array_len(&self, arr: VmValue) -> usize;
    fn array_get(&self, arr: VmValue, idx: usize) -> Option<VmValue>;
    fn array_set(&mut self, arr: VmValue, idx: usize, val: VmValue);
    fn array_push(&mut self, arr: VmValue, val: VmValue);
    fn array_pop(&mut self, arr: VmValue) -> Option<VmValue>;
    fn values_equal(&self, a: VmValue, b: VmValue) -> bool {
        a == b
    }
    fn same_value_zero(&self, a: VmValue, b: VmValue) -> bool {
        self.values_equal(a, b)
    }
    fn array_for_each(&self, arr: VmValue, f: &mut dyn FnMut(VmValue, usize));
    fn array_repack(&mut self, _arr: VmValue, _storage: vn_core::ArrayStorage) {}
    fn array_find(
        &self,
        _arr: VmValue,
        _needle: VmValue,
        _from_end: bool,
    ) -> crate::vm_value::Found {
        crate::vm_value::Found::Unsupported
    }
    fn array_fill_range(
        &mut self,
        _arr: VmValue,
        _value: VmValue,
        _start: usize,
        _end: usize,
    ) -> bool {
        false
    }
    fn array_reserve(&mut self, _arr: VmValue, _additional: usize) {}
    fn array_sort_natural(&mut self, _arr: VmValue) -> bool {
        false
    }
    fn array_reverse(&mut self, _arr: VmValue) -> bool {
        false
    }
    fn array_slice(&mut self, _arr: VmValue, _start: usize, _end: usize) -> Option<VmValue> {
        None
    }

    fn get_field(&self, obj: VmValue, key: &str) -> Option<VmValue>;
    fn set_field(&mut self, obj: VmValue, key: &str, val: VmValue);
    fn object_for_each(&self, _obj: VmValue, _f: &mut dyn FnMut(&str, VmValue)) {}
    fn map_for_each(&self, _map: VmValue, _f: &mut dyn FnMut(VmValue, VmValue)) {}
    fn get_object_shape(&self, _obj: VmValue) -> Option<Rc<crate::value::Shape>> {
        None
    }

    fn finalize(&mut self, obj: VmValue) -> VmValue {
        obj
    }

    fn call_vm(&mut self, callee: VmValue, args: &[VmValue])
        -> Result<VmValue, crate::NativeError>;

    fn call_vm_verified(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, crate::NativeError> {
        self.call_vm(callee, args)
    }

    fn verify_callback(
        &mut self,
        _callee: VmValue,
        _args: &[VmValue],
    ) -> Result<(), crate::NativeError> {
        Ok(())
    }

    fn method(&mut self, _recv: VmValue, _name: &str) -> Option<VmValue> {
        None
    }

    /// The bound `toString` of an instance whose class declares one, the
    /// text a program asked for when it defined it. `None` for every value
    /// that has no such user-written method.
    fn user_to_string(&mut self, _value: VmValue) -> Option<VmValue> {
        None
    }
    fn spawn_vm(&mut self, callee: VmValue, args: &[VmValue]) -> Result<VmValue, String>;

    fn suspend_timer(&mut self, ms: u64) -> VmValue;

    fn task_new(&mut self) -> VmValue {
        VmValue::null()
    }
    fn task_resolved(&mut self, _value: VmValue) -> VmValue {
        VmValue::null()
    }
    fn alloc_instance_of(&mut self, _class_id: u32) -> Option<VmValue> {
        None
    }
    fn find_class_id(&mut self, _module: &str, _name: &str) -> Option<u32> {
        None
    }
    fn class_home_id(&mut self, _module: &str, _name: &str) -> u32 {
        crate::value::reserve_class_id()
    }
    fn take_worker_entry(&mut self) -> bool {
        false
    }
    fn task_rejected(&mut self, _value: VmValue) -> VmValue {
        VmValue::null()
    }
    fn task_from_host(&mut self, _promise: crate::HostPromise, _open: crate::HostOpen) -> VmValue {
        VmValue::null()
    }
    fn task_gather(&mut self, _tasks: VmValue) -> Result<VmValue, String> {
        Err("task_gather: unsupported in this context".into())
    }
    fn task_yield(&mut self) -> VmValue {
        VmValue::null()
    }
    fn task_cancel(&mut self, _task: VmValue) -> Result<(), String> {
        Err("task_cancel: unsupported in this context".into())
    }

    fn capabilities(&self) -> &crate::capabilities::CapabilitySet {
        static DEFAULT_CAPS: crate::capabilities::CapabilitySet =
            crate::capabilities::CapabilitySet::sandbox();
        &DEFAULT_CAPS
    }

    fn print_silent(&self) -> bool {
        false
    }

    fn has_capability(&self, cap: vn_core::sandbox::Capability) -> bool {
        self.capabilities().has_capability(cap)
    }

    fn check_fs_read(&self, path: &str) -> bool {
        self.capabilities()
            .check_fs_read(std::path::Path::new(path))
    }

    fn check_fs_write(&self, path: &str) -> bool {
        self.capabilities()
            .check_fs_write(std::path::Path::new(path))
    }

    fn check_net_connect(&self, host: &str) -> bool {
        self.capabilities().check_net_connect(host)
    }

    fn check_net_listen(&self, port: i64) -> bool {
        self.capabilities().check_net_listen(port)
    }

    fn check_env(&self, key: &str) -> bool {
        self.capabilities().check_env(key)
    }

    fn check_ffi(&self) -> bool {
        self.capabilities().check_ffi()
    }

    fn fs_root(&self) -> Option<&std::path::Path> {
        None
    }

    fn resolve_fs_path(&self, path: &str) -> std::path::PathBuf {
        use std::path::Component;
        let rel = std::path::Path::new(path);
        let is_plain_relative = matches!(
            rel.components().next(),
            Some(Component::CurDir) | Some(Component::ParentDir) | Some(Component::Normal(_))
        );
        match self.fs_root() {
            Some(root) if is_plain_relative => root.join(rel),
            _ => rel.to_path_buf(),
        }
    }

    fn check_fs_read_path(&self, path: &std::path::Path) -> bool {
        self.capabilities().check_fs_read(path)
    }

    fn check_fs_write_path(&self, path: &std::path::Path) -> bool {
        self.capabilities().check_fs_write(path)
    }

    fn check_exec(&self) -> bool {
        self.capabilities().check_exec()
    }

    fn require_fs_read(&self, path: &std::path::Path) -> Result<(), crate::NativeError> {
        if self.check_fs_read_path(path) {
            Ok(())
        } else {
            Err(crate::NativeError::capability(
                vn_core::sandbox::Capability::FsRead.name(),
                path.to_string_lossy(),
            ))
        }
    }

    fn require_fs_write(&self, path: &std::path::Path) -> Result<(), crate::NativeError> {
        if self.check_fs_write_path(path) {
            Ok(())
        } else {
            Err(crate::NativeError::capability(
                vn_core::sandbox::Capability::FsWrite.name(),
                path.to_string_lossy(),
            ))
        }
    }

    fn resources(&mut self) -> &mut ResourceStore;

    fn is_static_receiver(&self, v: VmValue) -> bool {
        v.is_null()
    }

    fn resume_generator(&mut self, _generator: VmValue, _closing: bool) -> crate::NativeFnResult {
        Err(crate::NativeError::failure(
            "generators can only be resumed by the VM",
        ))
    }

    fn close_async_generator(&mut self, _generator: VmValue) -> VmValue {
        VmValue::null()
    }

    fn close_generator(&mut self, _generator: VmValue) -> Result<(), crate::NativeError> {
        Ok(())
    }

    fn as_bigint(&self, _v: VmValue) -> Option<num_bigint::BigInt> {
        None
    }

    fn as_decimal(&self, _v: VmValue) -> Option<bigdecimal::BigDecimal> {
        None
    }

    fn as_range(&self, _v: VmValue) -> Option<crate::value::RangeData> {
        None
    }

    fn as_map(&self, _v: VmValue) -> Option<crate::value::MapRef> {
        None
    }

    fn as_set(&self, _v: VmValue) -> Option<crate::value::SetRef> {
        None
    }

    fn alloc_range_data(&mut self, range: crate::value::RangeData) -> VmValue;

    fn range_element(&mut self, range: &crate::value::RangeData, raw: i64) -> VmValue {
        match range.elem {
            crate::value::RangeElem::Int => self.int_val(raw),
            crate::value::RangeElem::Char => {
                VmValue::from_char(crate::value::RangeData::char_of(raw))
            }
        }
    }

    fn map_key(&mut self, v: VmValue) -> Result<crate::value::MapKey, crate::NativeError> {
        Ok(crate::value::MapKey(v))
    }

    fn str_map_key(&mut self, s: &str) -> crate::value::MapKey {
        match VmValue::try_from_sso(s) {
            Some(v) => crate::value::MapKey(v),
            None => crate::value::MapKey(self.alloc_str(s)),
        }
    }

    fn collection_write_barrier(&mut self, _parent: VmValue, _child: VmValue) {}

    fn sealed_element(&self, _container: VmValue, _position: usize, value: VmValue) -> VmValue {
        value
    }

    fn alloc_obj(&mut self) -> VmValue {
        self.alloc_object()
    }

    fn call_static(&mut self, f: NativeFn) -> VmValue;

    fn get_class(&self, _name: &str) -> Option<std::rc::Rc<ClassObj>> {
        None
    }

    fn register_class(&mut self, _name: &str, _cls: std::rc::Rc<ClassObj>) {}

    fn class_from_value(&self, _value: VmValue) -> Option<std::rc::Rc<ClassObj>> {
        None
    }

    fn current_source_file(&self) -> Option<String> {
        None
    }

    fn spawn_isolate(
        &mut self,
        _module_path: &str,
        _export_name: &str,
        _args: Vec<crate::value::SendValue>,
    ) -> Result<crate::HostPromise, String> {
        Err("spawn_isolate: unsupported in this context".into())
    }

    fn alloc_instance(&mut self, _class_name: &str) -> Option<VmValue> {
        None
    }

    fn get_function_location(&self, _func_val: VmValue) -> Option<(String, String)> {
        None
    }

    fn load_module(&mut self, _specifier: &str) -> Result<VmValue, String> {
        Err("load_module not supported".to_string())
    }

    fn to_sendable(&self, _val: VmValue) -> Result<SendValue, String> {
        Err("to_sendable not supported".to_string())
    }

    fn parse_json(&mut self, _text: &str) -> Result<VmValue, String> {
        Err("parse_json not supported in this context".to_string())
    }

    fn stringify_json(&mut self, _value: VmValue) -> Result<String, String> {
        Err("stringify_json not supported in this context".to_string())
    }

    fn parse_toml(&mut self, _text: &str) -> Result<VmValue, String> {
        Err("parse_toml not supported in this context".to_string())
    }

    fn stringify_toml(&mut self, _value: VmValue) -> Result<String, String> {
        Err("stringify_toml not supported in this context".to_string())
    }

    fn parse_csv(
        &mut self,
        _text: &str,
        _delimiter: u8,
        _has_header: bool,
        _trim: bool,
    ) -> Result<VmValue, String> {
        Err("parse_csv not supported in this context".to_string())
    }

    fn stringify_csv(&mut self, _value: VmValue, _delimiter: u8) -> Result<String, String> {
        Err("stringify_csv not supported in this context".to_string())
    }

    fn define_metadata(&mut self, _target: VmValue, _key: &str, _value: VmValue) {}

    fn get_metadata(&self, _target: VmValue, _key: &str) -> Option<VmValue> {
        None
    }

    fn has_metadata(&self, _target: VmValue, _key: &str) -> bool {
        false
    }
}

pub type NativeFnResult = Result<VmValue, crate::NativeError>;
