use super::nominal::list_nominal;
use super::Ctx;
use std::sync::Arc;

pub(super) fn list_primitive(ctx: &mut Ctx, primitive: vn_core::LangPrimitive) {
    if let Some(module) = primitive.core_module() {
        let name = Arc::from(primitive.name());
        list_nominal(ctx, name, Some(Arc::from(module)), &[]);
    }
}
