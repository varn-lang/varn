use super::kind::TokenKind;
use crate::foreign_forms::ForeignForm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordClass {
    Reserved,
    Soft,
    Foreign,
}

impl WordClass {
    pub fn of(text: &str) -> Option<WordClass> {
        match TokenKind::keyword(text) {
            Some(kind) => kind.word_class(),
            None => ForeignForm::of_word(text).map(|_| WordClass::Foreign),
        }
    }
}
