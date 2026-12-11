const STRUCT_LINK: char = '#';

pub fn struct_link(source: &str, name: &str) -> String {
    format!("{source}{STRUCT_LINK}{name}")
}

pub fn struct_export(name: &str) -> String {
    format!("{STRUCT_LINK}{name}")
}

pub fn is_struct_link(local: &str) -> bool {
    local.contains(STRUCT_LINK)
}
