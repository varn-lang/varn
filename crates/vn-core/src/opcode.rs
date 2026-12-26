mod decoding;
mod late_bound;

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
    NewVariant,
    StrAppend,
    StrOwn,
    InstanceClass,
    ClassIdentity,
    ClosureFunction,
    LoadUpvalueOf,
    StoreUpvalueOf,
}
