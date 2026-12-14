use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Edition(u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditionError {
    Newer { year: u16 },
    Older { year: u16 },
}

impl Edition {
    pub const OLDEST: Edition = Edition(2026);
    pub const CURRENT: Edition = Edition(2026);
    pub const DEFAULT: Edition = Edition::OLDEST;

    pub const fn year(self) -> u16 {
        self.0
    }

    pub const fn from_year(year: u16) -> Result<Edition, EditionError> {
        if year > Edition::CURRENT.0 {
            Err(EditionError::Newer { year })
        } else if year < Edition::OLDEST.0 {
            Err(EditionError::Older { year })
        } else {
            Ok(Edition(year))
        }
    }
}

impl TryFrom<u16> for Edition {
    type Error = EditionError;

    fn try_from(year: u16) -> Result<Edition, EditionError> {
        Edition::from_year(year)
    }
}

impl From<Edition> for u16 {
    fn from(edition: Edition) -> u16 {
        edition.0
    }
}

impl fmt::Display for Edition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for EditionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditionError::Newer { year } => write!(
                f,
                "edition {year} is newer than this vn understands (newest: {}); update vn",
                Edition::CURRENT
            ),
            EditionError::Older { year } => write!(
                f,
                "edition {year} is no longer supported (oldest: {})",
                Edition::OLDEST
            ),
        }
    }
}

impl std::error::Error for EditionError {}
