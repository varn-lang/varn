#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SuspendLive {
    pub resume_ip: u32,
    pub regs: Vec<u16>,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum LocalPlace {
    Register(u16),
    Capture(u16),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LocalDebug {
    pub name: std::sync::Arc<str>,
    pub place: LocalPlace,
    pub after_line: u32,
    pub through_line: u32,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ExceptionRange {
    pub try_start_ip: u32,
    pub try_end_ip: u32,
    pub catch_ip: u32,
    pub err_reg: u8,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum ContractWitness {
    Slot(u32),
    Name(String),
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ParamContract {
    pub desc: String,
    pub witnesses: Vec<ContractWitness>,
}
