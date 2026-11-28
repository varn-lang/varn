use vn_types::NativeGroup;

#[path = "modules/runtime/ui/ui.rs"]
pub mod ui;

#[path = "modules/runtime/text/text.rs"]
pub mod text;

pub static GROUP: NativeGroup = NativeGroup {
    name: "ui",
    entries: &[
        ui::NATIVE_ENTRIES,
        ui::UIEVENTKIND_ENTRIES,
        ui::UIINJECTKIND_ENTRIES,
        ui::UICONTROLKIND_ENTRIES,
        text::NATIVE_ENTRIES,
    ],
};
