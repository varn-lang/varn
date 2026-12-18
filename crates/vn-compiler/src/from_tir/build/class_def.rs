use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_tir::TirClassDef;
use vn_tir::{BackendTy, DynReason};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn build_class_def(&mut self, def: &TirClassDef) -> Result<()> {
        for s in &def.prelude {
            self.lower_stmt(s)?;
        }

        let super_v = match &def.super_class {
            Some(e) => Some(self.lower_expr(e)?),
            None => None,
        };
        let mut class_v = self.emit(
            SsaOp::MakeClass {
                name: def.name.clone(),
                super_class: super_v,
            },
            BackendTy::Dynamic(DynReason::Runtime),
        );

        let enum_info = def.enum_id.and_then(|id| self.tir.enum_info(id));
        let reserved_statics: Vec<Arc<str>> =
            match (def.class_id.and_then(|cid| self.tir.class(cid)), enum_info) {
                (Some(ci), _) => ci.statics.iter().map(|s| s.name.clone()).collect(),
                (None, Some(ei)) => ei.statics.iter().map(|s| s.name.clone()).collect(),
                (None, None) => def.statics.iter().map(|(name, _)| name.clone()).collect(),
            };
        for sname in &reserved_statics {
            let reserved = self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Runtime));
            self.emit_effect(SsaOp::DefineMember {
                class: class_v,
                name: sname.clone(),
                member: reserved,
                kind: vn_core::MemberDef::Method { is_static: true },
            });
        }

        for v in &def.variants {
            let variant_v = self.emit(
                SsaOp::MakeEnumVariant {
                    def: Arc::new(vn_types::value::VariantDef {
                        enum_name: def.name.clone(),
                        variant_name: v.name.clone(),
                        tag: v.tag,
                        shared: enum_info.map_or(0, |info| info.fields.len()),
                        plain: enum_info.is_some_and(|info| info.plain),
                        fields: v.fields.clone(),
                    }),
                    class: class_v,
                },
                def.enum_id.map_or(
                    BackendTy::Dynamic(DynReason::Runtime),
                    BackendTy::enumeration,
                ),
            );
            for (slot, init) in &def.field_defaults {
                let value = self.lower_expr(init)?;
                self.emit_effect(SsaOp::SetFixedField {
                    object: variant_v,
                    value,
                    slot: *slot,
                    offset: 0,
                    access: vn_core::FieldAccess::Slot,
                });
            }
            self.emit_effect(SsaOp::DefineMember {
                class: class_v,
                name: v.name.clone(),
                member: variant_v,
                kind: vn_core::MemberDef::Method { is_static: true },
            });
            if let Some(enum_id) = def.enum_id
                && let Some(slot) = self.gslot(&vn_tir::variant_global(enum_id, &v.name))
            {
                self.emit_effect(SsaOp::StoreGlobalIdx {
                    slot,
                    value: variant_v,
                });
            }
        }

        let layout = match (def.class_id.and_then(|cid| self.tir.class(cid)), enum_info) {
            (Some(ci), _) => Some(ci.layout.clone()),
            (None, Some(info)) => Some(info.layout()),
            (None, None) => None,
        };
        if let Some(layout) = layout {
            self.emit_effect(SsaOp::DeclareLayout {
                class: class_v,
                layout: Arc::new(layout),
            });
        }

        self.build_class_methods(def, class_v)?;
        self.build_class_accessors(def, class_v)?;
        self.build_property_decorators(def, class_v)?;
        let defined = class_v;
        class_v = self.build_class_decorators(def, class_v)?;

        let store = self.global_store(&def.name, class_v);
        self.emit_effect(store);

        for (sname, init) in &def.statics {
            let Some(e) = init else {
                continue;
            };
            let value = self.lower_expr(e)?;
            self.emit_effect(SsaOp::SetProperty {
                object: defined,
                name: sname.clone(),
                value,
            });
        }

        for blk in &def.static_blocks {
            let fv = self.emit(
                SsaOp::MakeClosure {
                    func: blk.0,
                    upvalues: vec![],
                },
                BackendTy::Dynamic(DynReason::Runtime),
            );
            self.emit(
                SsaOp::Call {
                    callee: fv,
                    args: vec![],
                    shape: None,
                },
                BackendTy::Dynamic(DynReason::Boxed),
            );
        }

        for v in &def.variants {
            let Some(const_args) = &v.const_args else {
                continue;
            };
            let recv = self.emit(
                SsaOp::GetProperty {
                    object: class_v,
                    name: v.name.clone(),
                },
                BackendTy::Dynamic(DynReason::Runtime),
            );
            let mut args = Vec::with_capacity(const_args.len());
            for a in const_args {
                args.push(self.lower_expr(a)?);
            }
            self.emit(
                SsaOp::MethodCall {
                    recv,
                    name: Arc::from(vn_core::TokenKind::Constructor.as_str()),
                    args,
                },
                BackendTy::Dynamic(DynReason::Boxed),
            );
        }

        self.emit_effect(SsaOp::FreezeClass { class: defined });

        Ok(())
    }

    pub(super) fn select_value(
        &mut self,
        cond: Value,
        then_v: Value,
        else_v: Value,
        ty: BackendTy,
    ) -> Result<Value> {
        let then_blk = self.new_block();
        let else_blk = self.new_block();
        let join = self.new_block();
        let then_v = self.coerce(then_v, ty);
        let else_v = self.coerce(else_v, ty);
        let from = self.current;
        self.set_term(crate::ssa::ir::Terminator::Branch {
            cond,
            then_blk,
            then_args: vec![then_v],
            else_blk,
            else_args: vec![else_v],
        });
        self.add_pred(then_blk, from);
        self.add_pred(else_blk, from);
        self.seal_block(then_blk);
        self.seal_block(else_blk);
        let tp = self.add_block_param(then_blk, ty);
        let ep = self.add_block_param(else_blk, ty);
        let phi = self.add_block_param(join, ty);
        self.current = then_blk;
        self.set_term(crate::ssa::ir::Terminator::Jump {
            target: join,
            args: vec![tp],
        });
        self.add_pred(join, then_blk);
        self.current = else_blk;
        self.set_term(crate::ssa::ir::Terminator::Jump {
            target: join,
            args: vec![ep],
        });
        self.add_pred(join, else_blk);
        self.seal_block(join);
        self.current = join;
        Ok(phi)
    }
}
