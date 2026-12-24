use super::super::*;
use super::FastJsonParser;

pub(crate) enum Run {
    Closed,
    BeforeKey(usize),
    AfterValue(usize),
}

pub(in super::super) fn leading(rest: &[u8], token: Option<&[u8]>) -> Option<usize> {
    token
        .filter(|token| rest.starts_with(token))
        .map(<[u8]>::len)
}

impl FastJsonParser<'_, '_> {
    #[inline(always)]
    pub(in super::super) fn read_expected(
        &mut self,
        count: usize,
        token_length: impl Fn(&Self, usize, &[u8]) -> Option<usize>,
        mut value: impl FnMut(&mut Self, usize) -> Option<VmValue>,
    ) -> Option<Run> {
        for at in 0..count {
            self.skip_whitespace();
            let Some(length) = token_length(self, at, &self.bytes[self.pos..]) else {
                return Some(Run::BeforeKey(at));
            };
            self.pos += length;
            let read = value(self, at)?;
            self.values.push(read);
            self.skip_whitespace();
            match self.bytes.get(self.pos) {
                Some(b',') if at + 1 < count => self.pos += 1,
                Some(b'}') if at + 1 == count => {
                    self.pos += 1;
                    return Some(Run::Closed);
                }
                _ => return Some(Run::AfterValue(at + 1)),
            }
        }
        Some(Run::BeforeKey(0))
    }
}
