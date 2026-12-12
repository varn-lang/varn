use std::path::PathBuf;

use vn_core::fingerprint::fingerprint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity(pub u64);

impl Identity {
    pub fn refined_by(self, part: u64) -> Identity {
        let mut stamp = self.0.to_le_bytes().to_vec();
        stamp.extend_from_slice(&part.to_le_bytes());
        Identity(fingerprint(&stamp))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Toolchain {
    pub frontend: Identity,
    pub runtime: Identity,
}

pub fn producer_fingerprint() -> u32 {
    static FP: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *FP.get_or_init(|| {
        let mut stamp = Vec::new();
        match std::env::current_exe() {
            Ok(exe) => {
                stamp.extend_from_slice(exe.to_string_lossy().as_bytes());
                if let Ok(meta) = std::fs::metadata(&exe) {
                    stamp.extend_from_slice(&meta.len().to_le_bytes());
                    if let Ok(modified) = meta.modified()
                        && let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH)
                    {
                        stamp.extend_from_slice(&since.as_nanos().to_le_bytes());
                    }
                }
            }

            Err(_) => stamp.extend_from_slice(b"vn-unknown-producer"),
        }
        let hash = fingerprint(&stamp);
        (hash ^ (hash >> 32)) as u32
    })
}

pub const MAGIC: &[u8; 4] = b"VARN";

const ENVELOPE_VERSION: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum ArtifactKind {
    CheckerInterface = 2,

    StdImage = 3,

    JitCode = 4,

    ImportManifest = 5,

    AotBundle = 6,

    SourceStamps = 7,

    CachedProgram = 8,
}

impl ArtifactKind {
    fn from_u16(v: u16) -> Option<Self> {
        match v {
            2 => Some(Self::CheckerInterface),
            3 => Some(Self::StdImage),
            4 => Some(Self::JitCode),
            5 => Some(Self::ImportManifest),
            6 => Some(Self::AotBundle),
            7 => Some(Self::SourceStamps),
            8 => Some(Self::CachedProgram),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::CheckerInterface => "interfaz de checker",
            Self::StdImage => "imagen de stdlib",
            Self::JitCode => "codigo JIT",
            Self::ImportManifest => "manifiesto de imports",
            Self::AotBundle => "programa AOT",
            Self::SourceStamps => "huella de fuentes",
            Self::CachedProgram => "programa en cache",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ArtifactClass {
    Portable = 1,

    Native = 2,
}

impl ArtifactClass {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Portable),
            2 => Some(Self::Native),
            _ => None,
        }
    }

    fn producer_stamp(self) -> u32 {
        match self {
            Self::Portable => 0,
            Self::Native => producer_fingerprint(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactError {
    TooShort,
    BadMagic,

    UnknownEnvelope(u16),
    UnknownKind(u16),
    UnknownClass(u8),

    WrongKind {
        expected: ArtifactKind,
        found: ArtifactKind,
    },

    Superseded,

    Corrupt,
}

impl std::fmt::Display for ArtifactError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooShort => write!(f, "artefacto truncado"),
            Self::BadMagic => write!(f, "no es un artefacto de Varn"),
            Self::UnknownEnvelope(v) => {
                write!(f, "cabecera de artefacto v{v}, no reconocida por este vn")
            }
            Self::UnknownKind(k) => write!(f, "tipo de artefacto desconocido ({k})"),
            Self::UnknownClass(c) => write!(f, "clase de artefacto desconocida ({c})"),
            Self::WrongKind { expected, found } => write!(
                f,
                "se esperaba {}, el archivo lleva {}",
                expected.name(),
                found.name()
            ),
            Self::Superseded => write!(f, "compilado por otra version de Varn"),
            Self::Corrupt => write!(f, "artefacto corrupto (checksum no coincide)"),
        }
    }
}

pub fn get_cache_dir() -> PathBuf {
    vn_core::paths::vn_cache_dir()
}

const CHECKSUM_AT: usize = 21;
const HEADER_LEN: usize = CHECKSUM_AT + 8;

pub fn write_artifact(
    identity: Identity,
    kind: ArtifactKind,
    class: ArtifactClass,
    payload: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&ENVELOPE_VERSION.to_le_bytes());
    out.extend_from_slice(&(kind as u16).to_le_bytes());
    out.push(class as u8);
    out.extend_from_slice(&identity.0.to_le_bytes());
    out.extend_from_slice(&class.producer_stamp().to_le_bytes());
    out.extend_from_slice(&fingerprint(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub const ARTIFACT_HEADER_LEN: usize = HEADER_LEN;

pub fn read_header(
    identity: Identity,
    expected: ArtifactKind,
    bytes: &[u8],
) -> Result<u64, ArtifactError> {
    if bytes.len() < HEADER_LEN {
        return Err(ArtifactError::TooShort);
    }
    if &bytes[..4] != MAGIC {
        return Err(ArtifactError::BadMagic);
    }
    let Ok(envelope) = bytes[4..6].try_into().map(u16::from_le_bytes) else {
        return Err(ArtifactError::Corrupt);
    };
    if envelope != ENVELOPE_VERSION {
        return Err(ArtifactError::UnknownEnvelope(envelope));
    }
    let Ok(raw_kind) = bytes[6..8].try_into().map(u16::from_le_bytes) else {
        return Err(ArtifactError::Corrupt);
    };
    let Some(kind) = ArtifactKind::from_u16(raw_kind) else {
        return Err(ArtifactError::UnknownKind(raw_kind));
    };
    if kind != expected {
        return Err(ArtifactError::WrongKind {
            expected,
            found: kind,
        });
    }
    let Some(class) = ArtifactClass::from_u8(bytes[8]) else {
        return Err(ArtifactError::UnknownClass(bytes[8]));
    };
    let Ok(produced_for) = bytes[9..17].try_into().map(u64::from_le_bytes) else {
        return Err(ArtifactError::Corrupt);
    };
    if produced_for != identity.0 {
        return Err(ArtifactError::Superseded);
    }
    let Ok(producer) = bytes[17..CHECKSUM_AT].try_into().map(u32::from_le_bytes) else {
        return Err(ArtifactError::Corrupt);
    };
    if producer != class.producer_stamp() {
        return Err(ArtifactError::Superseded);
    }
    bytes[CHECKSUM_AT..HEADER_LEN]
        .try_into()
        .map(u64::from_le_bytes)
        .map_err(|_| ArtifactError::Corrupt)
}

pub fn read_artifact(
    identity: Identity,
    expected: ArtifactKind,
    bytes: &[u8],
) -> Result<&[u8], ArtifactError> {
    let expected_sum = read_header(identity, expected, bytes)?;
    let payload = &bytes[HEADER_LEN..];
    if fingerprint(payload) != expected_sum {
        return Err(ArtifactError::Corrupt);
    }
    Ok(payload)
}

pub fn artifact_identity(bytes: &[u8]) -> u64 {
    bytes
        .get(CHECKSUM_AT..HEADER_LEN)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}
