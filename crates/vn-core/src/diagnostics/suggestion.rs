use crate::source::SourceRange;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Applicability {
    Automatic,
    #[default]
    Manual,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Suggestion {
    pub message: String,

    pub range: Option<SourceRange>,

    pub replacement: Option<String>,

    #[serde(default)]
    pub applicability: Applicability,
}

impl Suggestion {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            range: None,
            replacement: None,
            applicability: Applicability::Manual,
        }
    }

    pub fn with_range(mut self, range: SourceRange) -> Self {
        self.range = Some(range);
        self
    }

    pub fn replace(mut self, text: impl Into<String>) -> Self {
        self.replacement = Some(text.into());
        self.applicability = Applicability::Automatic;
        self
    }

    pub fn did_you_mean(name: &str, range: SourceRange) -> Self {
        Self {
            message: format!("Did you mean `{name}`?"),
            range: Some(range),
            replacement: Some(name.to_owned()),
            applicability: Applicability::Manual,
        }
    }
}

impl std::fmt::Display for Suggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
