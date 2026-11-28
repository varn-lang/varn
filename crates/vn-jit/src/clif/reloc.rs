use cranelift_codegen::ir::{
    types, ExternalName, GlobalValueData, InstBuilder, UserExternalName, Value,
};
use cranelift_frontend::FunctionBuilder;
use rustc_hash::FxHashMap;
use std::sync::OnceLock;

use vn_jit_image::{AbsSym, JitHelpers};

const NS_HELPER: u32 = 1;
const NS_LITERAL: u32 = 2;
const NS_SHAPE: u32 = 3;
const NS_NATIVE: u32 = 4;
const NS_EPOCH: u32 = 5;

fn sym_name(sym: AbsSym) -> UserExternalName {
    let (namespace, index) = match sym {
        AbsSym::Helper(i) => (NS_HELPER, i),
        AbsSym::Literal(i) => (NS_LITERAL, i),
        AbsSym::Shape(i) => (NS_SHAPE, i),
        AbsSym::Native(i) => (NS_NATIVE, i),
        AbsSym::Epoch => (NS_EPOCH, 0),
    };
    UserExternalName::new(namespace, index)
}

pub(crate) fn sym_from_name(name: &UserExternalName) -> Option<AbsSym> {
    Some(match name.namespace {
        NS_HELPER => AbsSym::Helper(name.index),
        NS_LITERAL => AbsSym::Literal(name.index),
        NS_SHAPE => AbsSym::Shape(name.index),
        NS_NATIVE => AbsSym::Native(name.index),
        NS_EPOCH => AbsSym::Epoch,
        _ => return None,
    })
}

pub(in crate::clif) fn abs_value(b: &mut FunctionBuilder, sym: AbsSym) -> Value {
    let name = b.func.declare_imported_user_function(sym_name(sym));
    let gv = b.create_global_value(GlobalValueData::Symbol {
        name: ExternalName::user(name),
        offset: 0.into(),
        colocated: false,
        tls: false,
    });
    b.ins().symbol_value(types::I64, gv)
}

static HELPER_ORDINALS: OnceLock<FxHashMap<usize, u32>> = OnceLock::new();

pub(crate) fn bind_helpers(helpers: &JitHelpers) {
    HELPER_ORDINALS.get_or_init(|| {
        let mut ordinals = FxHashMap::default();
        for (i, &addr) in helpers.call_targets.iter().enumerate() {
            ordinals.entry(addr).or_insert(i as u32);
        }
        ordinals
    });
}

thread_local! {
    static PINNED_ADDRESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn reset_pinned_address() {
    PINNED_ADDRESS.with(|c| c.set(false));
}

pub(crate) fn pinned_address() -> bool {
    PINNED_ADDRESS.with(|c| c.get())
}

pub(in crate::clif) fn helper_value(b: &mut FunctionBuilder, helper: usize) -> Value {
    match HELPER_ORDINALS.get().and_then(|m| m.get(&helper)) {
        Some(&ordinal) => abs_value(b, AbsSym::Helper(ordinal)),
        None => {
            if helper != 0 {
                PINNED_ADDRESS.with(|c| c.set(true));
            }
            b.ins().iconst(types::I64, helper as i64)
        }
    }
}
