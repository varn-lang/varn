use std::fmt;

pub const INLINE_CAP: usize = 64;

pub struct StrBuf {
    inline: [u8; INLINE_CAP],
    len: usize,
    spilled: Option<String>,
}

impl Default for StrBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl StrBuf {
    pub(crate) fn new() -> Self {
        Self {
            inline: [0; INLINE_CAP],
            len: 0,
            spilled: None,
        }
    }

    pub(crate) fn expecting(bytes: usize) -> Self {
        let mut buf = Self::new();
        if bytes > INLINE_CAP {
            buf.spilled = Some(String::with_capacity(bytes * 2));
        }
        buf
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        match &self.spilled {
            Some(s) => s,

            None => std::str::from_utf8(&self.inline[..self.len])
                .expect("StrBuf only ever appends whole &str"),
        }
    }

    pub(crate) fn push_str(&mut self, s: &str) {
        if let Some(spilled) = &mut self.spilled {
            spilled.push_str(s);
            return;
        }
        if self.len + s.len() <= INLINE_CAP {
            self.inline[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
            self.len += s.len();
            return;
        }

        let mut spilled = String::with_capacity((self.len + s.len()) * 2);
        spilled.push_str(
            std::str::from_utf8(&self.inline[..self.len])
                .expect("StrBuf only ever appends whole &str"),
        );
        spilled.push_str(s);
        self.spilled = Some(spilled);
    }

    pub(crate) fn into_appendable(self) -> String {
        match self.spilled {
            Some(mut s) => {
                s.reserve(s.len());
                s
            }
            None => {
                let mut s = String::with_capacity((self.len * 2).max(INLINE_CAP));
                s.push_str(self.as_str());
                s
            }
        }
    }
}

impl fmt::Write for StrBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_str(s);
        Ok(())
    }
}
