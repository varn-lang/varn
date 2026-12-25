use super::super::obj::HeapObj;
use super::super::structs::{Heap, HeapInner};
use super::super::text_keys::{TextKey, TextKeys};
use super::super::young::YoungGen;

impl Heap {
    pub(crate) fn jit_str_layout() -> vn_jit_image::JitStrLayout {
        use super::super::str::{ascii_flag, HeapStr};
        use std::sync::Arc;

        fn first_byte(v: &HeapStr) -> u8 {
            unsafe { *(v as *const HeapStr as *const u8) }
        }

        let yes_text = "probe-ascii-01234567ab";
        assert_eq!(yes_text.len(), 22);
        let no_text = "é".repeat(11);
        assert_eq!(no_text.len(), 22);
        let yes_arc: Arc<str> = Arc::from(yes_text);
        let no_arc: Arc<str> = Arc::from(no_text.as_str());
        let yes_inner = Arc::as_ptr(&yes_arc) as *const u8 as usize;
        let no_inner = Arc::as_ptr(&no_arc) as *const u8 as usize;
        let shared_yes = HeapStr::shared(yes_arc);
        let shared_no = HeapStr::shared(no_arc);
        let inline_probe = HeapStr::inline("ab");
        let ext_buf = std::rc::Rc::new(std::cell::UnsafeCell::new("ext-probe".to_string()));
        let ext_probe = HeapStr::ext(std::rc::Rc::clone(&ext_buf), 9, ascii_flag::YES);
        let view_base: Arc<str> = Arc::from("abcdef");
        let view_probe = HeapStr::view(view_base, 0, 3, true);

        let shared_disc = first_byte(&shared_yes) as usize;
        for (other, name) in [
            (&inline_probe, "Inline"),
            (&ext_probe, "Ext"),
            (&view_probe, "View"),
        ] {
            assert_ne!(
                first_byte(other),
                shared_disc as u8,
                "HeapStr::Shared shares a discriminant with {name}"
            );
        }

        let HeapStr::Shared(yes_field, yes_flag) = &shared_yes else {
            unreachable!("HeapStr::shared builds the Shared variant")
        };
        let HeapStr::Shared(no_field, no_flag) = &shared_no else {
            unreachable!("HeapStr::shared builds the Shared variant")
        };
        let yes_origin = &shared_yes as *const HeapStr as usize;
        let no_origin = &shared_no as *const HeapStr as usize;
        let arc_off = yes_field as *const Arc<str> as usize - yes_origin;
        assert_eq!(
            no_field as *const Arc<str> as usize - no_origin,
            arc_off,
            "Shared Arc field moves between values"
        );
        let ascii_off = yes_flag as *const std::cell::Cell<u8> as usize - yes_origin;
        assert_eq!(
            no_flag as *const std::cell::Cell<u8> as usize - no_origin,
            ascii_off,
            "Shared ascii flag moves between values"
        );

        let words_at = |origin: usize| unsafe { *((origin + arc_off) as *const [usize; 2]) };
        let base_ptr = yes_inner - 2 * std::mem::size_of::<usize>();
        let yes_words = words_at(yes_origin);
        assert_eq!(
            yes_words.iter().position(|&word| word == base_ptr),
            Some(0),
            "Shared Arc base pointer probe failed (fat pointer order)"
        );
        assert_eq!(yes_words[1], 22, "Shared Arc length probe failed");
        assert_eq!(
            words_at(no_origin)[0],
            no_inner - 2 * std::mem::size_of::<usize>(),
            "Shared Arc pointer probe failed on the non-ascii twin"
        );

        let base = base_ptr;
        assert_eq!(
            unsafe { *(base as *const usize) },
            1,
            "Arc strong counter tripwire"
        );
        assert_eq!(
            unsafe { *((base + std::mem::size_of::<usize>()) as *const usize) },
            1,
            "Arc weak counter tripwire"
        );
        let data_off = 2 * std::mem::size_of::<usize>();
        assert_eq!(
            unsafe { std::slice::from_raw_parts((base + data_off) as *const u8, 22) },
            yes_text.as_bytes(),
            "Arc data tripwire"
        );

        let flag_byte = |origin: usize| unsafe { *((origin + ascii_off) as *const u8) };
        assert_eq!(flag_byte(yes_origin), ascii_flag::YES);
        assert_eq!(flag_byte(no_origin), ascii_flag::NO);

        let offset_in =
            |field: *const u8, whole: &HeapStr| field as usize - whole as *const HeapStr as usize;
        let HeapStr::Inline { len, ascii, bytes } = &inline_probe else {
            unreachable!("HeapStr::inline builds the Inline variant")
        };
        let inline_len_off = offset_in(std::ptr::from_ref(len), &inline_probe);
        let inline_ascii_off = offset_in(ascii.as_ptr(), &inline_probe);
        let inline_bytes_off = offset_in(bytes.as_ptr(), &inline_probe);
        let HeapStr::View {
            base: view_text,
            start,
            len,
            ascii,
        } = &view_probe
        else {
            unreachable!("HeapStr::view builds the View variant")
        };
        let view_base_off = offset_in(std::ptr::from_ref(view_text).cast(), &view_probe);
        let view_start_off = offset_in(std::ptr::from_ref(start).cast(), &view_probe);
        let view_len_off = offset_in(std::ptr::from_ref(len).cast(), &view_probe);
        let view_ascii_off = offset_in(ascii.as_ptr(), &view_probe);
        let view_arc =
            unsafe { *((&raw const view_probe as usize + view_base_off) as *const usize) };
        assert_eq!(
            view_arc + data_off,
            view_text.as_ptr() as usize,
            "View Arc pointer probe failed (fat pointer order)"
        );
        assert_ne!(
            first_byte(&inline_probe),
            first_byte(&view_probe),
            "HeapStr::Inline shares a discriminant with View"
        );
        assert_ne!(
            first_byte(&ext_probe),
            first_byte(&view_probe),
            "HeapStr::Ext shares a discriminant with View"
        );
        assert_ne!(
            first_byte(&ext_probe),
            first_byte(&inline_probe),
            "HeapStr::Ext shares a discriminant with Inline"
        );
        assert!(
            [
                inline_len_off,
                inline_ascii_off,
                inline_bytes_off,
                view_ascii_off
            ]
            .iter()
            .all(|&off| off != 0),
            "a HeapStr field sits where the discriminant is read"
        );

        let keyed = HeapObj::Str(TextKey::default(), HeapStr::inline("ab"));
        let HeapObj::Str(key, _) = &keyed else {
            unreachable!("the probe is a text")
        };
        let key_off = vn_types::cell::HEADER_BYTES + std::ptr::from_ref(key) as usize
            - &raw const keyed as usize;
        YoungGen::probe_born_layout();

        vn_jit_image::JitStrLayout {
            shared_disc,
            shared_arc_off: arc_off,
            shared_ascii_off: ascii_off,
            arc_data_off: data_off,
            inline_disc: first_byte(&inline_probe) as usize,
            inline_len_off,
            inline_ascii_off,
            inline_bytes_off,
            view_disc: first_byte(&view_probe) as usize,
            view_base_off,
            view_start_off,
            view_len_off,
            view_ascii_off,
            ascii_yes: ascii_flag::YES as usize,
            key_off,
            key_cells_off: super::RCBOX_PREFIX
                + std::mem::offset_of!(HeapInner, text_keys)
                + TextKeys::CELLS_OFF
                + vn_types::cell::VEC_PTR_OFF,
        }
    }
}
