use serde::{Deserialize, Serialize};

use super::operands::{SsaObjectSpreadPart, SsaSpread, SsaUpvalue, SsaVar};
use super::operators::{SsaBinOp, SsaUnOp};
use super::{BlockId, ValueId};

pub const NOT_AN_INSTANCE: i64 = -1;
pub const NOT_A_CLASS: i64 = -2;

pub const NOT_OF_THIS_MODULE: i32 = -1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SsaOp {
    ConstInt(i64),
    ConstU64(u64),
    ConstF32(f32),
    ConstFloat(f64),
    ConstBool(bool),
    ConstNull,
    ConstStr(std::sync::Arc<str>),
    Binary {
        op: SsaBinOp,
        lhs: ValueId,
        rhs: ValueId,
    },

    Unary {
        op: SsaUnOp,
        operand: ValueId,
    },

    SelfCall {
        args: Vec<ValueId>,
    },

    Call {
        callee: ValueId,
        args: Vec<ValueId>,
        shape: Option<u32>,
    },

    CallDirect {
        target: std::sync::Arc<str>,
        slot: Option<u32>,
        callee: ValueId,
        args: Vec<ValueId>,
        shape: Option<u32>,
    },

    AllocInstance {
        class: ValueId,
        payload_size: u32,
    },

    LoadGlobalIdx(u32),

    ArrayGetIndex {
        object: ValueId,
        index: ValueId,
    },

    BytesGetIndex {
        object: ValueId,
        index: ValueId,
    },

    ArraySetIndex {
        object: ValueId,
        index: ValueId,
        value: ValueId,
    },

    BytesSetIndex {
        object: ValueId,
        index: ValueId,
        value: ValueId,
    },

    MapGetIndex {
        object: ValueId,
        index: ValueId,
    },

    MapSetIndex {
        object: ValueId,
        index: ValueId,
        value: ValueId,
    },

    ConstChar(char),

    ConstBigInt(std::sync::Arc<str>),

    ConstDecimal(#[serde(with = "decimal_text")] bigdecimal::BigDecimal),
    ConstType(std::sync::Arc<str>),

    MakeEnumVariant {
        def: std::sync::Arc<crate::value::VariantDef>,
        class: ValueId,
    },

    NewVariant {
        template: ValueId,
        tag: i64,
        shared: u16,
        payload: Vec<ValueId>,
    },

    IntrinsicCall {
        object: ValueId,
        args: Vec<ValueId>,
        wire: u8,
    },

    LoadNativeGlobalIdx(u32),

    Try {
        handler: BlockId,
    },

    PopTry,

    CatchParam,

    StoreGlobalIdx {
        slot: u32,
        value: ValueId,
    },

    MakeClosure {
        func: u32,
        upvalues: Vec<SsaUpvalue>,
    },

    LoadCaptured {
        var: SsaVar,
    },

    StoreCaptured {
        var: SsaVar,
        value: ValueId,
    },

    LoadUpvalue {
        closure: Option<ValueId>,
        index: u32,
    },

    StoreUpvalue {
        closure: Option<ValueId>,
        index: u32,
        value: ValueId,
    },

    CloseUpvalues {
        vars: Vec<SsaVar>,
    },

    Cast {
        operand: ValueId,
    },

    Convert {
        operand: ValueId,
        conv: vn_core::ValueConv,
    },

    IsNull {
        operand: ValueId,
    },

    TypeTest {
        value: ValueId,
        class: ValueId,
    },

    KindOf {
        operand: ValueId,
    },

    ToString {
        operand: ValueId,
    },

    IsArray {
        operand: ValueId,
    },

    GetEnumTag {
        operand: ValueId,
    },

    InstanceClass {
        operand: ValueId,
    },

    ClassIdentity {
        operand: ValueId,
    },

    ClosureFunction {
        operand: ValueId,
    },

    GetEnumName {
        operand: ValueId,
    },

    BuildStr {
        parts: Vec<ValueId>,
    },

    BuildArray {
        elements: Vec<ValueId>,
        storage: vn_core::ArrayStorage,
    },

    BuildMap {
        pairs: Vec<(ValueId, ValueId)>,
    },

    BuildObject {
        pairs: Vec<(std::sync::Arc<str>, ValueId)>,
    },

    GetProperty {
        object: ValueId,
        name: std::sync::Arc<str>,
    },

    GetSlotMethod {
        object: ValueId,
        slot: u16,
    },

    InterfaceGet {
        object: ValueId,
        selector: u32,
    },

    InterfaceSet {
        object: ValueId,
        value: ValueId,
        selector: u32,
    },

    InterfaceInvoke {
        recv: ValueId,
        selector: u32,
        args: Vec<ValueId>,
    },

    BindReceiver {
        receiver: ValueId,
        function: ValueId,
    },

    SetProperty {
        object: ValueId,
        value: ValueId,
        name: std::sync::Arc<str>,
    },

    GetIndex {
        object: ValueId,
        index: ValueId,
    },

    SetIndex {
        object: ValueId,
        index: ValueId,
        value: ValueId,
    },

    ArrayLength {
        operand: ValueId,
    },

    StrLength {
        operand: ValueId,
    },

    BytesLength {
        operand: ValueId,
    },

    MethodCall {
        recv: ValueId,
        name: std::sync::Arc<str>,
        args: Vec<ValueId>,
    },

    InvokeSlot {
        recv: ValueId,
        slot: u16,
        args: Vec<ValueId>,
    },

    CallNativeOp {
        object: ValueId,
        args: Vec<ValueId>,
        op_id: u64,
    },

    ArrayPush {
        array: ValueId,
        value: ValueId,
    },

    This,

    GetFixedField {
        object: ValueId,
        slot: u16,
        offset: u32,
        access: vn_core::FieldAccess,
    },

    SetFixedField {
        object: ValueId,
        value: ValueId,
        slot: u16,
        offset: u32,
        access: vn_core::FieldAccess,
    },

    MakeClass {
        name: std::sync::Arc<str>,
        super_class: Option<ValueId>,
    },

    FreezeClass {
        class: ValueId,
    },

    DeclareLayout {
        class: ValueId,
        layout: std::sync::Arc<vn_core::layout::ClassLayout>,
    },

    DefineMember {
        class: ValueId,
        name: std::sync::Arc<str>,
        member: ValueId,
        kind: vn_core::MemberDef,
    },

    GetSuper {
        name: std::sync::Arc<str>,
    },

    GetSuperSlot {
        slot: u16,
    },

    LoadGlobal(std::sync::Arc<str>),

    StoreGlobal {
        name: std::sync::Arc<str>,
        value: ValueId,
    },

    BuildTuple {
        elements: Vec<ValueId>,
    },

    BuildArraySpread {
        elements: Vec<SsaSpread>,
    },

    BuildObjectSpread {
        parts: Vec<SsaObjectSpreadPart>,
    },

    ObjectMerge {
        target: ValueId,
        source: ValueId,
    },

    ObjectRest {
        object: ValueId,
        skip_keys: Vec<std::sync::Arc<str>>,
    },

    GetPropertyMaybe {
        object: ValueId,
        name: std::sync::Arc<str>,
    },

    AssertNotNull {
        operand: ValueId,
    },

    Range {
        start: ValueId,
        end: ValueId,
        inclusive: bool,
    },

    SuperCall {
        args: Vec<ValueId>,
    },

    SuperMethodCall {
        name: std::sync::Arc<str>,
        args: Vec<ValueId>,
    },

    SuperInvokeSlot {
        slot: u16,
        args: Vec<ValueId>,
    },

    ExtensionCall {
        func: std::sync::Arc<str>,
        slot: Option<u32>,
        recv: ValueId,
        args: Vec<ValueId>,
    },

    CallNativeSpread {
        object: ValueId,
        array: ValueId,
        op_id: u64,
    },

    CallSpread {
        callee: ValueId,
        receiver: Option<ValueId>,
        args: Vec<SsaSpread>,
    },

    LoadModule {
        source: std::sync::Arc<str>,
    },

    ModuleSlot {
        object: ValueId,
        slot: u16,
    },

    StoreModuleSlot {
        slot: u16,
        value: ValueId,
    },

    Await {
        operand: ValueId,
    },

    Spawn {
        operand: ValueId,
    },

    Yield {
        operand: ValueId,
    },

    GenFrame,

    GenLoad {
        frame: ValueId,
        slot: u16,
    },

    GenStore {
        frame: ValueId,
        slot: u16,
        value: ValueId,
    },

    GenSave,

    GenRestore,
}

mod decimal_text {
    use bigdecimal::BigDecimal;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &BigDecimal, ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&value.to_plain_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<BigDecimal, D::Error> {
        String::deserialize(de)?
            .parse()
            .map_err(|_| serde::de::Error::custom("malformed decimal constant"))
    }
}
