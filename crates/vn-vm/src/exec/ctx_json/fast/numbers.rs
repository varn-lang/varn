use super::super::*;
use super::FastJsonParser;

use super::super::number::exact_decimal;

const INT_DIGITS: usize = 18;

impl<'a, 'ctx> FastJsonParser<'a, 'ctx> {
    pub(in super::super) fn number_text(&mut self) -> Option<&str> {
        if !matches!(self.peek()?, b'0'..=b'9' | b'-') {
            return None;
        }
        let start = self.pos;
        self.parse_number()?;
        self.text.get(start..self.pos)
    }

    #[inline]
    pub(in super::super) fn parse_number(&mut self) -> Option<VmValue> {
        let start = self.pos;
        let negative = self.bytes.get(start) == Some(&b'-');
        let whole = start + usize::from(negative);
        let mut mantissa: u64 = 0;
        let point = self.digits(whole, &mut mantissa);
        if point == whole || (self.bytes[whole] == b'0' && point - whole > 1) {
            return None;
        }
        if !matches!(self.bytes.get(point), Some(b'.' | b'e' | b'E')) {
            self.pos = point;
            if point - whole <= INT_DIGITS {
                let value = mantissa as i64;
                return Some(VmValue::from_int(if negative { -value } else { value }));
            }
            return self.long_integer(start);
        }
        let mut end = point;
        let mut fraction = 0;
        if self.bytes[point] == b'.' {
            end = self.digits(point + 1, &mut mantissa);
            fraction = end - point - 1;
            if fraction == 0 {
                return None;
            }
        }
        let scientific = matches!(self.bytes.get(end), Some(b'e' | b'E'));
        if scientific {
            let sign = usize::from(matches!(self.bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = end + 1 + sign;
            end = self.digits(exponent, &mut 0);
            if end == exponent {
                return None;
            }
        }
        self.pos = end;
        let digits = point - whole + fraction;
        let exact = (!scientific && digits <= INT_DIGITS)
            .then(|| exact_decimal(mantissa, fraction))
            .flatten();
        let magnitude = match exact {
            Some(value) => value,
            None => self.text.get(whole..end)?.parse().ok()?,
        };
        if !magnitude.is_finite() {
            return None;
        }
        Some(VmValue::from_f64(if negative {
            -magnitude
        } else {
            magnitude
        }))
    }

    #[inline(always)]
    fn digits(&self, from: usize, mantissa: &mut u64) -> usize {
        let mut at = from;
        while let Some(digit) = self.bytes.get(at).map(|b| b.wrapping_sub(b'0'))
            && digit < 10
        {
            *mantissa = mantissa.wrapping_mul(10).wrapping_add(u64::from(digit));
            at += 1;
        }
        at
    }

    #[cold]
    fn long_integer(&mut self, start: usize) -> Option<VmValue> {
        let text = self.text.get(start..self.pos)?;
        if let Ok(value) = text.parse::<i64>() {
            return Some(VmValue::from_int(value));
        }
        Some(self.ctx.heap.alloc_bigint(text.parse().ok()?))
    }
}
