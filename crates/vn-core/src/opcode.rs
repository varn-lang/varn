#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OpCode {
    LoadConst,
    LoadNull,
    LoadTrue,
    LoadFalse,
    LoadInt,
    Move,
    LoadGlobal,
    StoreGlobal,
    DefineGlobal,
    DefineGlobalIdx,
    LoadGlobalIdx,
    StoreGlobalIdx,
    LoadUpvalue,
    StoreUpvalue,
    CloseUpvalue,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Negate,
    Not,
    ToString,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Ushr,
    Jump,
    JumpIfFalse,
    JumpIfTrue,
    Loop,
    Call,
    CallMethod,
    InvokeVirtual,
    InvokeSlot,
    SuperInvokeSlot,
    CallSpread,
    Return,
    BuildArray,
    BuildTuple,
    BuildObject,
    BuildObjectWithShape,
    GetIndex,
    SetIndex,
    ObjectRest,
    ObjectKeys,
    ObjectMerge,
    GetProperty,
    GetPropertyMaybe,
    SetProperty,
    GetFixedField,
    SetFixedField,
    GetSuper,

    MakeClosure,

    MakeClass,

    Inherit,

    Method,

    DefineStatic,

    DefineGetter,

    DefineSetter,

    DefineStaticGetter,

    DefineStaticSetter,

    DeclareLayout,

    AllocInstance,

    FreezeClass,

    BindMethod,

    KindOf,

    TypeTest,

    In,

    IsNull,

    IsArray,

    AssertNotNull,

    StrConcat,

    StrLength,

    StrSlice,

    ArrayLength,

    ArrayPush,

    ArrayPop,

    ArrayExtend,

    WrapSpread,

    MakeEnumVariant,

    GetEnumTag,

    Await,

    Spawn,

    GenFrame,

    Try,

    Throw,

    PopTry,

    LoadModule,

    LoadModuleSlot,

    StoreModuleSlot,

    InvokeRuntimeStatic,

    AddImm,
    SubImm,

    BuildStr,

    LoadIntZero,
    LoadIntOne,
    LoadIntMinusOne,

    AddInt,
    SubInt,
    MulInt,
    DivInt,
    LtInt,
    GtInt,
    LteInt,
    GteInt,
    EqInt,
    NeqInt,

    AddFloat,
    SubFloat,
    MulFloat,
    DivFloat,
    ModFloat,
    PowFloat,
    LtFloat,
    GtFloat,
    LteFloat,
    GteFloat,
    EqFloat,
    NeqFloat,

    EqStr,
    NeqStr,

    ModInt,
    PowInt,

    Intrinsic,

    LoadStaticFn,

    CallSelf,

    Nop,

    ArrayGetIndex,
    ArraySetIndex,

    BytesGetIndex,
    BytesSetIndex,

    CallNativeOp,

    IntrinsicDirect,

    LoadNativeGlobalIdx,

    BuildMap,
    MapGetIndex,
    MapSetIndex,

    Convert,

    BytesLength,

    LtImm,
    LteImm,
    GtImm,
    GteImm,
    EqImm,
    NeqImm,

    EqBool,
    NeqBool,
    EqChar,
    NeqChar,

    GetSlotMethod,
    GetSuperSlot,

    GenLoad,
    GenStore,
    GenSave,
    GenRestore,
    BinU64,
    GetEnumName,
    CallNativeOpSpread,
    IfaceGet,
    IfaceSet,
    IfaceInvoke,
}

impl OpCode {
    pub const fn is_late_bound(self) -> bool {
        match self {
            Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Mod
            | Self::Pow
            | Self::Eq
            | Self::Neq
            | Self::Lt
            | Self::Lte
            | Self::Gt
            | Self::Gte
            | Self::GetIndex
            | Self::SetIndex
            | Self::GetProperty
            | Self::GetPropertyMaybe
            | Self::SetProperty
            | Self::CallMethod
            | Self::LoadGlobal
            | Self::StoreGlobal => true,
            Self::LoadConst
            | Self::LoadNull
            | Self::LoadTrue
            | Self::LoadFalse
            | Self::LoadInt
            | Self::Move
            | Self::DefineGlobal
            | Self::DefineGlobalIdx
            | Self::LoadGlobalIdx
            | Self::StoreGlobalIdx
            | Self::LoadUpvalue
            | Self::StoreUpvalue
            | Self::CloseUpvalue
            | Self::Negate
            | Self::Not
            | Self::ToString
            | Self::BitAnd
            | Self::BitOr
            | Self::BitXor
            | Self::Shl
            | Self::Shr
            | Self::Ushr
            | Self::Jump
            | Self::JumpIfFalse
            | Self::JumpIfTrue
            | Self::Loop
            | Self::Call
            | Self::InvokeVirtual
            | Self::InvokeSlot
            | Self::SuperInvokeSlot
            | Self::CallSpread
            | Self::Return
            | Self::BuildArray
            | Self::BuildTuple
            | Self::BuildObject
            | Self::BuildObjectWithShape
            | Self::ObjectRest
            | Self::ObjectKeys
            | Self::ObjectMerge
            | Self::GetFixedField
            | Self::SetFixedField
            | Self::GetSuper
            | Self::MakeClosure
            | Self::MakeClass
            | Self::Inherit
            | Self::Method
            | Self::DefineStatic
            | Self::DefineGetter
            | Self::DefineSetter
            | Self::DefineStaticGetter
            | Self::DefineStaticSetter
            | Self::DeclareLayout
            | Self::AllocInstance
            | Self::FreezeClass
            | Self::BindMethod
            | Self::KindOf
            | Self::TypeTest
            | Self::In
            | Self::IsNull
            | Self::IsArray
            | Self::AssertNotNull
            | Self::StrConcat
            | Self::StrLength
            | Self::StrSlice
            | Self::ArrayLength
            | Self::ArrayPush
            | Self::ArrayPop
            | Self::ArrayExtend
            | Self::WrapSpread
            | Self::MakeEnumVariant
            | Self::GetEnumTag
            | Self::GetEnumName
            | Self::CallNativeOpSpread
            | Self::Await
            | Self::Spawn
            | Self::GenFrame
            | Self::Try
            | Self::Throw
            | Self::PopTry
            | Self::LoadModule
            | Self::LoadModuleSlot
            | Self::StoreModuleSlot
            | Self::InvokeRuntimeStatic
            | Self::AddImm
            | Self::SubImm
            | Self::BuildStr
            | Self::LoadIntZero
            | Self::LoadIntOne
            | Self::LoadIntMinusOne
            | Self::BinU64
            | Self::AddInt
            | Self::SubInt
            | Self::MulInt
            | Self::DivInt
            | Self::LtInt
            | Self::GtInt
            | Self::LteInt
            | Self::GteInt
            | Self::EqInt
            | Self::NeqInt
            | Self::AddFloat
            | Self::SubFloat
            | Self::MulFloat
            | Self::DivFloat
            | Self::ModFloat
            | Self::PowFloat
            | Self::LtFloat
            | Self::GtFloat
            | Self::LteFloat
            | Self::GteFloat
            | Self::EqFloat
            | Self::NeqFloat
            | Self::EqStr
            | Self::NeqStr
            | Self::ModInt
            | Self::PowInt
            | Self::Intrinsic
            | Self::LoadStaticFn
            | Self::CallSelf
            | Self::Nop
            | Self::ArrayGetIndex
            | Self::ArraySetIndex
            | Self::BytesGetIndex
            | Self::BytesSetIndex
            | Self::CallNativeOp
            | Self::IntrinsicDirect
            | Self::LoadNativeGlobalIdx
            | Self::BuildMap
            | Self::MapGetIndex
            | Self::MapSetIndex
            | Self::Convert
            | Self::BytesLength
            | Self::LtImm
            | Self::LteImm
            | Self::GtImm
            | Self::GteImm
            | Self::EqImm
            | Self::NeqImm
            | Self::EqBool
            | Self::NeqBool
            | Self::EqChar
            | Self::NeqChar
            | Self::GetSlotMethod
            | Self::IfaceGet
            | Self::IfaceSet
            | Self::IfaceInvoke
            | Self::GetSuperSlot
            | Self::GenLoad
            | Self::GenStore
            | Self::GenSave
            | Self::GenRestore => false,
        }
    }

    #[inline(always)]
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(OpCode::LoadConst),
            1 => Some(OpCode::LoadNull),
            2 => Some(OpCode::LoadTrue),
            3 => Some(OpCode::LoadFalse),
            4 => Some(OpCode::LoadInt),
            5 => Some(OpCode::Move),
            6 => Some(OpCode::LoadGlobal),
            7 => Some(OpCode::StoreGlobal),
            8 => Some(OpCode::DefineGlobal),
            9 => Some(OpCode::DefineGlobalIdx),
            10 => Some(OpCode::LoadGlobalIdx),
            11 => Some(OpCode::StoreGlobalIdx),
            12 => Some(OpCode::LoadUpvalue),
            13 => Some(OpCode::StoreUpvalue),
            14 => Some(OpCode::CloseUpvalue),
            15 => Some(OpCode::Add),
            16 => Some(OpCode::Sub),
            17 => Some(OpCode::Mul),
            18 => Some(OpCode::Div),
            19 => Some(OpCode::Mod),
            20 => Some(OpCode::Pow),
            21 => Some(OpCode::Negate),
            22 => Some(OpCode::Not),
            23 => Some(OpCode::ToString),
            24 => Some(OpCode::Eq),
            25 => Some(OpCode::Neq),
            26 => Some(OpCode::Lt),
            27 => Some(OpCode::Lte),
            28 => Some(OpCode::Gt),
            29 => Some(OpCode::Gte),
            30 => Some(OpCode::BitAnd),
            31 => Some(OpCode::BitOr),
            32 => Some(OpCode::BitXor),
            33 => Some(OpCode::Shl),
            34 => Some(OpCode::Shr),
            35 => Some(OpCode::Ushr),
            36 => Some(OpCode::Jump),
            37 => Some(OpCode::JumpIfFalse),
            38 => Some(OpCode::JumpIfTrue),
            39 => Some(OpCode::Loop),
            40 => Some(OpCode::Call),
            41 => Some(OpCode::CallMethod),
            42 => Some(OpCode::InvokeVirtual),
            43 => Some(OpCode::InvokeSlot),
            44 => Some(OpCode::SuperInvokeSlot),
            45 => Some(OpCode::CallSpread),
            46 => Some(OpCode::Return),
            47 => Some(OpCode::BuildArray),
            48 => Some(OpCode::BuildTuple),
            49 => Some(OpCode::BuildObject),
            50 => Some(OpCode::BuildObjectWithShape),
            51 => Some(OpCode::GetIndex),
            52 => Some(OpCode::SetIndex),
            53 => Some(OpCode::ObjectRest),
            54 => Some(OpCode::ObjectKeys),
            55 => Some(OpCode::ObjectMerge),
            56 => Some(OpCode::GetProperty),
            57 => Some(OpCode::GetPropertyMaybe),
            58 => Some(OpCode::SetProperty),
            59 => Some(OpCode::GetFixedField),
            60 => Some(OpCode::SetFixedField),
            61 => Some(OpCode::GetSuper),
            62 => Some(OpCode::MakeClosure),
            63 => Some(OpCode::MakeClass),
            64 => Some(OpCode::Inherit),
            65 => Some(OpCode::Method),
            66 => Some(OpCode::DefineStatic),
            67 => Some(OpCode::DefineGetter),
            68 => Some(OpCode::DefineSetter),
            69 => Some(OpCode::DefineStaticGetter),
            70 => Some(OpCode::DefineStaticSetter),
            71 => Some(OpCode::DeclareLayout),
            72 => Some(OpCode::AllocInstance),
            73 => Some(OpCode::FreezeClass),
            74 => Some(OpCode::BindMethod),
            75 => Some(OpCode::KindOf),
            76 => Some(OpCode::TypeTest),
            77 => Some(OpCode::In),
            78 => Some(OpCode::IsNull),
            79 => Some(OpCode::IsArray),
            80 => Some(OpCode::AssertNotNull),
            81 => Some(OpCode::StrConcat),
            82 => Some(OpCode::StrLength),
            83 => Some(OpCode::StrSlice),
            84 => Some(OpCode::ArrayLength),
            85 => Some(OpCode::ArrayPush),
            86 => Some(OpCode::ArrayPop),
            87 => Some(OpCode::ArrayExtend),
            88 => Some(OpCode::WrapSpread),
            89 => Some(OpCode::MakeEnumVariant),
            90 => Some(OpCode::GetEnumTag),
            91 => Some(OpCode::Await),
            92 => Some(OpCode::Spawn),
            93 => Some(OpCode::GenFrame),
            94 => Some(OpCode::Try),
            95 => Some(OpCode::Throw),
            96 => Some(OpCode::PopTry),
            97 => Some(OpCode::LoadModule),
            98 => Some(OpCode::LoadModuleSlot),
            99 => Some(OpCode::StoreModuleSlot),
            100 => Some(OpCode::InvokeRuntimeStatic),
            101 => Some(OpCode::AddImm),
            102 => Some(OpCode::SubImm),
            103 => Some(OpCode::BuildStr),
            104 => Some(OpCode::LoadIntZero),
            105 => Some(OpCode::LoadIntOne),
            106 => Some(OpCode::LoadIntMinusOne),
            107 => Some(OpCode::AddInt),
            108 => Some(OpCode::SubInt),
            109 => Some(OpCode::MulInt),
            110 => Some(OpCode::DivInt),
            111 => Some(OpCode::LtInt),
            112 => Some(OpCode::GtInt),
            113 => Some(OpCode::LteInt),
            114 => Some(OpCode::GteInt),
            115 => Some(OpCode::EqInt),
            116 => Some(OpCode::NeqInt),
            117 => Some(OpCode::AddFloat),
            118 => Some(OpCode::SubFloat),
            119 => Some(OpCode::MulFloat),
            120 => Some(OpCode::DivFloat),
            121 => Some(OpCode::ModFloat),
            122 => Some(OpCode::PowFloat),
            123 => Some(OpCode::LtFloat),
            124 => Some(OpCode::GtFloat),
            125 => Some(OpCode::LteFloat),
            126 => Some(OpCode::GteFloat),
            127 => Some(OpCode::EqFloat),
            128 => Some(OpCode::NeqFloat),
            129 => Some(OpCode::EqStr),
            130 => Some(OpCode::NeqStr),
            131 => Some(OpCode::ModInt),
            132 => Some(OpCode::PowInt),
            133 => Some(OpCode::Intrinsic),
            134 => Some(OpCode::LoadStaticFn),
            135 => Some(OpCode::CallSelf),
            136 => Some(OpCode::Nop),
            137 => Some(OpCode::ArrayGetIndex),
            138 => Some(OpCode::ArraySetIndex),
            139 => Some(OpCode::BytesGetIndex),
            140 => Some(OpCode::BytesSetIndex),
            141 => Some(OpCode::CallNativeOp),
            142 => Some(OpCode::IntrinsicDirect),
            143 => Some(OpCode::LoadNativeGlobalIdx),
            144 => Some(OpCode::BuildMap),
            145 => Some(OpCode::MapGetIndex),
            146 => Some(OpCode::MapSetIndex),
            147 => Some(OpCode::Convert),
            148 => Some(OpCode::BytesLength),
            149 => Some(OpCode::LtImm),
            150 => Some(OpCode::LteImm),
            151 => Some(OpCode::GtImm),
            152 => Some(OpCode::GteImm),
            153 => Some(OpCode::EqImm),
            154 => Some(OpCode::NeqImm),
            155 => Some(OpCode::EqBool),
            156 => Some(OpCode::NeqBool),
            157 => Some(OpCode::EqChar),
            158 => Some(OpCode::NeqChar),
            159 => Some(OpCode::GetSlotMethod),
            160 => Some(OpCode::GetSuperSlot),
            161 => Some(OpCode::GenLoad),
            162 => Some(OpCode::GenStore),
            163 => Some(OpCode::GenSave),
            164 => Some(OpCode::GenRestore),
            165 => Some(OpCode::BinU64),
            166 => Some(OpCode::GetEnumName),
            167 => Some(OpCode::CallNativeOpSpread),
            168 => Some(OpCode::IfaceGet),
            169 => Some(OpCode::IfaceSet),
            170 => Some(OpCode::IfaceInvoke),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn from_u16(v: u16) -> Option<Self> {
        Self::from_u8(v as u8)
    }

    /// Opcode without validation, for the interpreter hot loop.
    ///
    /// # Safety
    ///
    /// `v` must be a valid opcode discriminant of a chunk that passed
    /// `vn_types::bytecode::verify_chunk`. Every validated instruction decodes
    /// to a known opcode, so the loop only ever reads valid discriminants.
    #[inline(always)]
    pub unsafe fn from_u8_unchecked(v: u8) -> Self {
        debug_assert!(Self::from_u8(v).is_some());
        unsafe { std::mem::transmute::<u8, OpCode>(v) }
    }
}
