pub fn record_slot<'a>(name: &str, names: impl IntoIterator<Item = &'a str>) -> usize {
    names.into_iter().filter(|other| *other < name).count()
}
