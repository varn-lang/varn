crate::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum RuntimeOp {
        Conform => "conform",
        Decode => "decode",
        DecodeIn => "decode-in",
        VerifyCall => "verify-call",
        VerifySpread => "verify-spread",
        VerifyMethod => "verify-method",
        VerifyMethodSpread => "verify-method-spread",
        VerifySuper => "verify-super",
        VerifySuperSpread => "verify-super-spread",
        StrIndex => "str-index",
        StrStep => "str-step",
        CharOf => "char-of",
        Inherited => "inherited",
        ParseTyped => "parse-typed",
        Meta => "meta",
        Copy => "copy",
        Parallel => "parallel",
        ParallelEntry => "parallel-entry",
        AdoptElements => "adopt-elements",
        Fits => "fits",
        FitsIn => "fits-in",
        Reify => "reify",
        ReifyIn => "reify-in",
        Stamp => "stamp",
        TypeArgs => "type-args",
        MergeTypeArgs => "merge-type-args",
        ParseCsvTyped => "parse-csv-typed",
    }
}

impl RuntimeOp {
    pub const fn id(self) -> u64 {
        self as u64
    }
}
