use std::sync::{Arc, OnceLock};

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::SsaProto;

pub struct EncodedSsa {
    bytes: Box<[u8]>,
    decoded: OnceLock<Option<SsaProto>>,
}

impl EncodedSsa {
    fn decode(&self) -> Option<&SsaProto> {
        self.decoded
            .get_or_init(|| postcard::from_bytes::<SsaProto>(&self.bytes).ok())
            .as_ref()
    }
}

#[derive(Clone)]
pub enum PortableSsa {
    Available(Arc<SsaProto>),
    Encoded(Arc<EncodedSsa>),
    Unavailable(Arc<str>),
}

impl Default for PortableSsa {
    fn default() -> Self {
        Self::Unavailable(Arc::from("not built from typed SSA"))
    }
}

impl std::fmt::Debug for PortableSsa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Available(_) | Self::Encoded(_) => f.write_str("PortableSsa::Available"),
            Self::Unavailable(why) => f
                .debug_tuple("PortableSsa::Unavailable")
                .field(why)
                .finish(),
        }
    }
}

impl PartialEq for PortableSsa {
    fn eq(&self, other: &Self) -> bool {
        match (self.get(), other.get()) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.unavailable() == other.unavailable(),
            (Some(_), None) | (None, Some(_)) => false,
        }
    }
}

impl PortableSsa {
    pub fn get(&self) -> Option<&SsaProto> {
        match self {
            Self::Available(ssa) => Some(ssa),
            Self::Encoded(encoded) => encoded.decode(),
            Self::Unavailable(_) => None,
        }
    }

    pub fn get_mut(&mut self) -> Option<&mut SsaProto> {
        if let Self::Encoded(encoded) = self {
            let decoded = encoded.decode()?.clone();
            *self = Self::Available(Arc::new(decoded));
        }
        match self {
            Self::Available(ssa) => Some(Arc::make_mut(ssa)),
            Self::Encoded(_) | Self::Unavailable(_) => None,
        }
    }

    pub fn unavailable(&self) -> Option<&str> {
        match self {
            Self::Available(_) | Self::Encoded(_) => None,
            Self::Unavailable(why) => Some(why),
        }
    }
}

struct RawBytes<'a>(&'a [u8]);

impl Serialize for RawBytes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

struct OwnedBytes(Box<[u8]>);

impl<'de> Deserialize<'de> for OwnedBytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Raw;
        impl<'de> Visitor<'de> for Raw {
            type Value = OwnedBytes;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the encoded SSA bytes")
            }

            fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Self::Value, E> {
                Ok(OwnedBytes(bytes.into()))
            }

            fn visit_byte_buf<E: de::Error>(self, bytes: Vec<u8>) -> Result<Self::Value, E> {
                Ok(OwnedBytes(bytes.into_boxed_slice()))
            }
        }
        deserializer.deserialize_bytes(Raw)
    }
}

impl Serialize for PortableSsa {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Available(ssa) => {
                let bytes =
                    postcard::to_allocvec(ssa.as_ref()).map_err(serde::ser::Error::custom)?;
                serializer.serialize_newtype_variant("PortableSsa", 0, "Encoded", &RawBytes(&bytes))
            }
            Self::Encoded(encoded) => serializer.serialize_newtype_variant(
                "PortableSsa",
                0,
                "Encoded",
                &RawBytes(&encoded.bytes),
            ),
            Self::Unavailable(why) => {
                serializer.serialize_newtype_variant("PortableSsa", 1, "Unavailable", why)
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename = "PortableSsa")]
enum Wire {
    Encoded(OwnedBytes),
    Unavailable(Arc<str>),
}

impl<'de> Deserialize<'de> for PortableSsa {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Encoded(bytes) => Self::Encoded(Arc::new(EncodedSsa {
                bytes: bytes.0,
                decoded: OnceLock::new(),
            })),
            Wire::Unavailable(why) => Self::Unavailable(why),
        })
    }
}
