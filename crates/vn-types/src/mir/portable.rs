use std::sync::{Arc, OnceLock};

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::MirProto;

pub struct EncodedMir {
    bytes: Box<[u8]>,
    decoded: OnceLock<Option<MirProto>>,
}

impl EncodedMir {
    fn decode(&self) -> Option<&MirProto> {
        self.decoded
            .get_or_init(|| postcard::from_bytes::<MirProto>(&self.bytes).ok())
            .as_ref()
    }
}

#[derive(Clone)]
pub enum PortableMir {
    Available(Arc<MirProto>),
    Encoded(Arc<EncodedMir>),
    Unavailable(Arc<str>),
}

impl Default for PortableMir {
    fn default() -> Self {
        Self::Unavailable(Arc::from("not built from typed SSA"))
    }
}

impl std::fmt::Debug for PortableMir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Available(_) | Self::Encoded(_) => f.write_str("PortableMir::Available"),
            Self::Unavailable(why) => f
                .debug_tuple("PortableMir::Unavailable")
                .field(why)
                .finish(),
        }
    }
}

impl PartialEq for PortableMir {
    fn eq(&self, other: &Self) -> bool {
        match (self.get(), other.get()) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.unavailable() == other.unavailable(),
            (Some(_), None) | (None, Some(_)) => false,
        }
    }
}

impl PortableMir {
    pub fn get(&self) -> Option<&MirProto> {
        match self {
            Self::Available(ssa) => Some(ssa),
            Self::Encoded(encoded) => encoded.decode(),
            Self::Unavailable(_) => None,
        }
    }

    pub fn get_mut(&mut self) -> Option<&mut MirProto> {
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

impl Serialize for PortableMir {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Available(ssa) => {
                let bytes =
                    postcard::to_allocvec(ssa.as_ref()).map_err(serde::ser::Error::custom)?;
                serializer.serialize_newtype_variant("PortableMir", 0, "Encoded", &RawBytes(&bytes))
            }
            Self::Encoded(encoded) => serializer.serialize_newtype_variant(
                "PortableMir",
                0,
                "Encoded",
                &RawBytes(&encoded.bytes),
            ),
            Self::Unavailable(why) => {
                serializer.serialize_newtype_variant("PortableMir", 1, "Unavailable", why)
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename = "PortableMir")]
enum Wire {
    Encoded(OwnedBytes),
    Unavailable(Arc<str>),
}

impl<'de> Deserialize<'de> for PortableMir {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Encoded(bytes) => Self::Encoded(Arc::new(EncodedMir {
                bytes: bytes.0,
                decoded: OnceLock::new(),
            })),
            Wire::Unavailable(why) => Self::Unavailable(why),
        })
    }
}
