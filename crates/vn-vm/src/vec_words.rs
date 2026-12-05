pub(crate) struct VecWords {
    pub ptr_off: usize,
    pub len_off: usize,
    pub cap_off: usize,
}

pub(crate) fn probe<T>(v: &Vec<T>) -> VecWords {
    assert_eq!(
        std::mem::size_of::<Vec<T>>(),
        std::mem::size_of::<[usize; 3]>(),
        "Vec layout probe: Vec is not three words"
    );
    assert_ne!(
        v.len(),
        v.capacity(),
        "Vec layout probe: length and capacity must differ"
    );
    let words: [usize; 3] = unsafe { std::mem::transmute_copy(v) };
    let find = |value: usize| {
        words
            .iter()
            .position(|&word| word == value)
            .expect("Vec layout probe failed")
            * std::mem::size_of::<usize>()
    };
    VecWords {
        ptr_off: find(v.as_ptr() as usize),
        len_off: find(v.len()),
        cap_off: find(v.capacity()),
    }
}
