use vn_types::ssa::SsaOp;

pub(crate) fn dest_droppable(kind: &SsaOp) -> bool {
    use SsaOp::*;
    matches!(
        kind,
        SelfCall { .. }
            | SuperCall { .. }
            | SuperMethodCall { .. }
            | ExtensionCall { .. }
            | IntrinsicCall { .. }
            | CallNativeOp { .. }
    )
}

pub(crate) fn faults_out_of_range(kind: &SsaOp) -> bool {
    matches!(
        kind,
        SsaOp::ArrayGetIndex { .. } | SsaOp::BytesGetIndex { .. }
    )
}
