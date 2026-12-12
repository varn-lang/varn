use pulp::{Arch, Simd, WithSimd};

const BLOCK_BYTES: usize = 64;

const fn block_lanes<T>() -> usize {
    BLOCK_BYTES / std::mem::size_of::<T>()
}

struct Find<'a, T> {
    haystack: &'a [T],
    needle: T,
}

impl<T: Copy + PartialEq> WithSimd for Find<'_, T> {
    type Output = Option<usize>;

    #[inline(always)]
    fn with_simd<S: Simd>(self, simd: S) -> Option<usize> {
        simd.vectorize(
            #[inline(always)]
            || first_match(self.haystack, self.needle),
        )
    }
}

struct Rfind<'a, T> {
    haystack: &'a [T],
    needle: T,
}

impl<T: Copy + PartialEq> WithSimd for Rfind<'_, T> {
    type Output = Option<usize>;

    #[inline(always)]
    fn with_simd<S: Simd>(self, simd: S) -> Option<usize> {
        simd.vectorize(
            #[inline(always)]
            || last_match(self.haystack, self.needle),
        )
    }
}

#[inline(always)]
fn any_equal<T: Copy + PartialEq>(block: &[T], needle: T) -> bool {
    let mut hit = false;
    for &x in block {
        hit |= x == needle;
    }
    hit
}

#[inline(always)]
fn first_match<T: Copy + PartialEq>(haystack: &[T], needle: T) -> Option<usize> {
    let lanes = block_lanes::<T>().max(1);
    let mut blocks = haystack.chunks_exact(lanes);
    let mut base = 0;
    for block in blocks.by_ref() {
        if any_equal(block, needle) {
            return block.iter().position(|&x| x == needle).map(|at| base + at);
        }
        base += lanes;
    }
    blocks
        .remainder()
        .iter()
        .position(|&x| x == needle)
        .map(|at| base + at)
}

#[inline(always)]
fn last_match<T: Copy + PartialEq>(haystack: &[T], needle: T) -> Option<usize> {
    let lanes = block_lanes::<T>().max(1);
    let mut blocks = haystack.rchunks_exact(lanes);
    let mut end = haystack.len();
    for block in blocks.by_ref() {
        if any_equal(block, needle) {
            return block
                .iter()
                .rposition(|&x| x == needle)
                .map(|at| end - lanes + at);
        }
        end -= lanes;
    }
    blocks.remainder().iter().rposition(|&x| x == needle)
}

pub fn find<T: Copy + PartialEq>(haystack: &[T], needle: T) -> Option<usize> {
    Arch::new().dispatch(Find { haystack, needle })
}

pub fn rfind<T: Copy + PartialEq>(haystack: &[T], needle: T) -> Option<usize> {
    Arch::new().dispatch(Rfind { haystack, needle })
}
