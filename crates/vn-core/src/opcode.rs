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
            54 => Some(OpCode::ObjectMerge),
            55 => Some(OpCode::GetProperty),
            56 => Some(OpCode::GetPropertyMaybe),
            57 => Some(OpCode::SetProperty),
            58 => Some(OpCode::GetFixedField),
            59 => Some(OpCode::SetFixedField),
            60 => Some(OpCode::GetSuper),
            61 => Some(OpCode::MakeClosure),
            62 => Some(OpCode::MakeClass),
            63 => Some(OpCode::Inherit),
            64 => Some(OpCode::Method),
            65 => Some(OpCode::DefineStatic),
            66 => Some(OpCode::DefineGetter),
            67 => Some(OpCode::DefineSetter),
            68 => Some(OpCode::DefineStaticGetter),
            69 => Some(OpCode::DefineStaticSetter),
            70 => Some(OpCode::DeclareLayout),
            71 => Some(OpCode::AllocInstance),
            72 => Some(OpCode::FreezeClass),
            73 => Some(OpCode::BindMethod),
            74 => Some(OpCode::KindOf),
            75 => Some(OpCode::TypeTest),
            76 => Some(OpCode::In),
            77 => Some(OpCode::IsNull),
            78 => Some(OpCode::IsArray),
            79 => Some(OpCode::AssertNotNull),
            80 => Some(OpCode::StrConcat),
            81 => Some(OpCode::StrLength),
            82 => Some(OpCode::StrSlice),
            83 => Some(OpCode::ArrayLength),
            84 => Some(OpCode::ArrayPush),
            85 => Some(OpCode::ArrayPop),
            86 => Some(OpCode::ArrayExtend),
            87 => Some(OpCode::WrapSpread),
            88 => Some(OpCode::MakeEnumVariant),
            89 => Some(OpCode::GetEnumTag),
            90 => Some(OpCode::Await),
            91 => Some(OpCode::Spawn),
            92 => Some(OpCode::GenFrame),
            93 => Some(OpCode::Try),
            94 => Some(OpCode::Throw),
            95 => Some(OpCode::PopTry),
            96 => Some(OpCode::LoadModule),
            97 => Some(OpCode::LoadModuleSlot),
            98 => Some(OpCode::StoreModuleSlot),
            99 => Some(OpCode::InvokeRuntimeStatic),
            100 => Some(OpCode::AddImm),
            101 => Some(OpCode::SubImm),
            102 => Some(OpCode::BuildStr),
            103 => Some(OpCode::LoadIntZero),
            104 => Some(OpCode::LoadIntOne),
            105 => Some(OpCode::LoadIntMinusOne),
            106 => Some(OpCode::AddInt),
            107 => Some(OpCode::SubInt),
            108 => Some(OpCode::MulInt),
            109 => Some(OpCode::DivInt),
            110 => Some(OpCode::LtInt),
            111 => Some(OpCode::GtInt),
            112 => Some(OpCode::LteInt),
            113 => Some(OpCode::GteInt),
            114 => Some(OpCode::EqInt),
            115 => Some(OpCode::NeqInt),
            116 => Some(OpCode::AddFloat),
            117 => Some(OpCode::SubFloat),
            118 => Some(OpCode::MulFloat),
            119 => Some(OpCode::DivFloat),
            120 => Some(OpCode::ModFloat),
            121 => Some(OpCode::PowFloat),
            122 => Some(OpCode::LtFloat),
            123 => Some(OpCode::GtFloat),
            124 => Some(OpCode::LteFloat),
            125 => Some(OpCode::GteFloat),
            126 => Some(OpCode::EqFloat),
            127 => Some(OpCode::NeqFloat),
            128 => Some(OpCode::EqStr),
            129 => Some(OpCode::NeqStr),
            130 => Some(OpCode::ModInt),
            131 => Some(OpCode::PowInt),
            132 => Some(OpCode::Intrinsic),
            133 => Some(OpCode::LoadStaticFn),
            134 => Some(OpCode::CallSelf),
            135 => Some(OpCode::Nop),
            136 => Some(OpCode::ArrayGetIndex),
            137 => Some(OpCode::ArraySetIndex),
            138 => Some(OpCode::BytesGetIndex),
            139 => Some(OpCode::BytesSetIndex),
            140 => Some(OpCode::CallNativeOp),
            141 => Some(OpCode::IntrinsicDirect),
            142 => Some(OpCode::LoadNativeGlobalIdx),
            143 => Some(OpCode::BuildMap),
            144 => Some(OpCode::MapGetIndex),
            145 => Some(OpCode::MapSetIndex),
            146 => Some(OpCode::Convert),
            147 => Some(OpCode::BytesLength),
            148 => Some(OpCode::LtImm),
            149 => Some(OpCode::LteImm),
            150 => Some(OpCode::GtImm),
            151 => Some(OpCode::GteImm),
            152 => Some(OpCode::EqImm),
            153 => Some(OpCode::NeqImm),
            154 => Some(OpCode::EqBool),
            155 => Some(OpCode::NeqBool),
            156 => Some(OpCode::EqChar),
            157 => Some(OpCode::NeqChar),
            158 => Some(OpCode::GetSlotMethod),
            159 => Some(OpCode::GetSuperSlot),
            160 => Some(OpCode::GenLoad),
            161 => Some(OpCode::GenStore),
            162 => Some(OpCode::GenSave),
            163 => Some(OpCode::GenRestore),
            164 => Some(OpCode::BinU64),
            165 => Some(OpCode::GetEnumName),
            166 => Some(OpCode::CallNativeOpSpread),
            167 => Some(OpCode::IfaceGet),
            168 => Some(OpCode::IfaceSet),
            169 => Some(OpCode::IfaceInvoke),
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
