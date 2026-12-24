use super::*;

mod containers;
mod expected;
mod literals;
mod numbers;
mod strings;

impl<'a, 'ctx> FastJsonParser<'a, 'ctx> {
    pub(super) fn new(ctx: &'ctx mut ExecCtx, text: &'a str) -> Self {
        FastJsonParser {
            text,
            bytes: text.as_bytes(),
            pos: 0,
            depth: 0,
            unescaped: String::new(),
            values: Vec::new(),
            ctx,
        }
    }

    pub(super) fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == MAX_NESTING {
            return None;
        }
        self.depth += 1;
        let parsed = read(self);
        self.depth -= 1;
        parsed
    }

    pub(super) fn next_value(&self) -> usize {
        self.values.len()
    }

    pub(super) fn keep(&mut self, value: VmValue) {
        self.values.push(value);
    }

    pub(super) fn place(&mut self, at: usize, value: VmValue) {
        self.values[at] = value;
    }

    pub(super) fn fill_to(&mut self, count: usize) {
        self.values.resize(count, VmValue::null());
    }

    pub(super) fn close_array(&mut self, first: usize) -> VmValue {
        let items = &self.values[first..];
        let storage = vn_types::vm_value::ArrayRepr::infer_storage(items);
        let array = self.ctx.heap.alloc_array_slice_vm(storage, items);
        self.values.truncate(first);
        array
    }

    pub(super) fn close_map(&mut self, first: usize) -> VmValue {
        let count = (self.values.len() - first) / 2;
        let map = self.ctx.heap.alloc_map_sized(count);
        for pair in self.values[first..].chunks_exact(2) {
            let key = vn_types::value::MapKey(pair[0]);
            self.ctx.heap.map_put(map, key, pair[1]);
        }
        self.values.truncate(first);
        map
    }

    pub(super) fn close_object(
        &mut self,
        first: usize,
        shape: &std::rc::Rc<vn_types::Shape>,
    ) -> VmValue {
        let object = self
            .ctx
            .heap
            .alloc_object_with_shape_slice(shape, &self.values[first..]);
        self.values.truncate(first);
        object
    }

    pub(super) fn at_end(&self) -> bool {
        self.pos == self.bytes.len()
    }

    pub(super) fn advance(&mut self, by: usize) {
        self.pos += by;
    }

    pub(super) fn peek_raw(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    #[inline(always)]
    pub(super) fn skip_whitespace(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    #[inline(always)]
    pub(super) fn peek(&mut self) -> Option<u8> {
        self.skip_whitespace();
        self.bytes.get(self.pos).copied()
    }
}

pub(super) use expected::{leading, Run};

pub(super) fn fast_parse_json(ctx: &mut ExecCtx, text: &str) -> Option<VmValue> {
    let mut parser = FastJsonParser::new(ctx, text);
    let val = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.pos == parser.bytes.len() {
        Some(val)
    } else {
        None
    }
}

pub(super) struct FastJsonParser<'a, 'ctx> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    unescaped: String,
    values: Vec<VmValue>,
    pub(super) ctx: &'ctx mut ExecCtx,
}
