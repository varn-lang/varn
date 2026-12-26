use super::super::obj::HeapObj;
use super::super::structs::Heap;
use crate::value::VmValue;

impl Heap {
    pub(crate) fn jit_array_layout() -> vn_jit_image::JitArrayLayout {
        let mut slots_probe: Vec<Option<HeapObj>> = Vec::with_capacity(7);
        for _ in 0..3 {
            slots_probe.push(None);
        }

        let slots_ptr_off = crate::vec_words::probe(&slots_probe).ptr_off;

        let (disc_off, elems_ptr_off, elems_len_off, elems_cap_off, elems_owned_bit) = {
            use vn_types::vm_value::{ArrayRepr, CellVec};
            let mut boxed_vec: Vec<VmValue> = Vec::with_capacity(7);
            for _ in 0..3 {
                boxed_vec.push(VmValue::null());
            }
            let vec_ptr = boxed_vec.as_ptr() as usize;
            let repr = ArrayRepr::Boxed(0, vn_types::BoxedElems::new(CellVec::from_vec(boxed_vec)));
            let base = &repr as *const _ as *const u8;
            let disc = unsafe { *base.add(ArrayRepr::DISC_OFF) };
            assert_eq!(
                disc, 0,
                "ArrayRepr::Boxed discriminant must read 0 at DISC_OFF"
            );
            let ptr_off = ArrayRepr::ELEMS_UNION_OFF + CellVec::<VmValue>::PTR_OFF;
            let len_off = ArrayRepr::ELEMS_UNION_OFF + CellVec::<VmValue>::LEN_OFF;
            let cap_off = ArrayRepr::ELEMS_UNION_OFF + CellVec::<VmValue>::CAP_OFF;
            let probed_ptr = unsafe { *(base.add(ptr_off) as *const usize) };
            let probed_len = unsafe { *(base.add(len_off) as *const usize) };
            assert_eq!(
                probed_ptr, vec_ptr,
                "elems tripwire: Boxed Vec ptr mismatch"
            );
            assert_eq!(probed_len, 3, "elems tripwire: Boxed Vec len mismatch");

            let i64_repr = ArrayRepr::I64(0, CellVec::from_vec(vec![0, 0, 0]));
            let i64_disc =
                unsafe { *(&i64_repr as *const _ as *const u8).add(ArrayRepr::DISC_OFF) };
            assert_eq!(i64_disc, 1, "ArrayRepr::I64 discriminant must read 1");
            let f64_repr = ArrayRepr::F64(0, CellVec::from_vec(vec![0.0, 0.0, 0.0]));
            let f64_disc =
                unsafe { *(&f64_repr as *const _ as *const u8).add(ArrayRepr::DISC_OFF) };
            assert_eq!(f64_disc, 2, "ArrayRepr::F64 discriminant must read 2");
            let char_repr = ArrayRepr::Char(0, CellVec::from_vec(vec!['a', 'b', 'c']));
            let char_disc =
                unsafe { *(&char_repr as *const _ as *const u8).add(ArrayRepr::DISC_OFF) };
            assert_eq!(char_disc, 3, "ArrayRepr::Char discriminant must read 3");
            let bool_repr = ArrayRepr::Bool(0, CellVec::from_vec(vec![true, false, true]));
            let bool_disc =
                unsafe { *(&bool_repr as *const _ as *const u8).add(ArrayRepr::DISC_OFF) };
            assert_eq!(bool_disc, 4, "ArrayRepr::Bool discriminant must read 4");
            let ref_repr = ArrayRepr::Ref(0, CellVec::new());
            let ref_disc =
                unsafe { *(&ref_repr as *const _ as *const u8).add(ArrayRepr::DISC_OFF) };
            assert_eq!(ref_disc, 5, "ArrayRepr::Ref discriminant must read 5");

            let mut typed = ArrayRepr::I64(0, CellVec::new());
            typed.remember_element(u32::MAX);
            let base = &typed as *const _ as *const u8;
            let element = unsafe { *(base.add(ArrayRepr::ELEMENT_OFF) as *const u32) };
            assert_eq!(element, u32::MAX, "ArrayRepr element type offset mismatch");

            (
                ArrayRepr::DISC_OFF,
                ptr_off,
                len_off,
                cap_off,
                CellVec::<VmValue>::OWNED_BIT,
            )
        };

        let mut repr_cell = std::mem::MaybeUninit::<vn_types::vm_value::ArrayRepr>::uninit();
        let arr = unsafe {
            vn_types::VmArray::init_at(
                repr_cell.as_mut_ptr(),
                vn_types::vm_value::ArrayRepr::boxed(vec![VmValue::null()]),
            )
        };
        let data = repr_cell.as_ptr() as usize;
        let slot: Option<HeapObj> = Some(HeapObj::Array(arr));
        let size = std::mem::size_of::<Option<HeapObj>>();
        let bytes = unsafe { std::slice::from_raw_parts(&slot as *const _ as *const u8, size) };
        let array_tag = bytes[0] as usize;
        let payload_off = (0..=size - 8)
            .find(|&off| usize::from_ne_bytes(bytes[off..off + 8].try_into().unwrap()) == data)
            .expect("array payload probe failed")
            + vn_types::cell::HEADER_BYTES;
        let tuple_slot: Option<HeapObj> = Some(HeapObj::Tuple(arr));
        let tuple_tag = unsafe { *(&tuple_slot as *const _ as *const u8) } as usize;
        assert_ne!(
            tuple_tag, array_tag,
            "HeapObj::Tuple and HeapObj::Array share a tag"
        );
        unsafe { arr.drop_at() };

        let mut table_cell = std::mem::MaybeUninit::<vn_types::value::ValueMap>::uninit();
        let map = unsafe {
            vn_types::value::MapRef::init_at(
                table_cell.as_mut_ptr(),
                vn_types::value::ValueMap::new(),
            )
        };
        let mut set_cell = std::mem::MaybeUninit::<vn_types::value::ValueSet>::uninit();
        let set = unsafe {
            vn_types::value::SetRef::init_at(
                set_cell.as_mut_ptr(),
                vn_types::value::ValueSet::with_capacity(0),
            )
        };
        let tables = [
            (HeapObj::Map(map), table_cell.as_ptr() as usize),
            (HeapObj::Set(set), set_cell.as_ptr() as usize),
        ];
        for (obj, table) in &tables {
            let base = obj as *const HeapObj as *const u8;
            let held =
                unsafe { *(base.add(payload_off - vn_types::cell::HEADER_BYTES) as *const usize) };
            assert_eq!(
                held, *table,
                "Map and Set must share the array payload slot"
            );
        }
        unsafe { map.drop_at() };
        unsafe { set.drop_at() };

        let none_slot: Option<HeapObj> = None;
        let none_tag = unsafe { *(&none_slot as *const _ as *const u8) } as usize;
        assert_ne!(array_tag, none_tag, "Option<HeapObj> niche probe failed");

        let str_slot: Option<HeapObj> = Some(HeapObj::Str(
            super::super::text_keys::TextKey::default(),
            super::super::str::HeapStr::inline(""),
        ));
        let str_tag = unsafe { *(&str_slot as *const _ as *const u8) } as usize;
        assert_ne!(str_tag, none_tag, "Option<HeapObj> niche probe failed");
        assert_ne!(
            str_tag, array_tag,
            "HeapObj::Str and HeapObj::Array share a tag"
        );

        vn_jit_image::JitArrayLayout {
            state_off: vn_types::cell::HEADER_STATE_OFF,
            kind_off: vn_types::cell::HEADER_KIND_OFF,
            remembered_state: super::super::cells::SlotState::Remembered as usize,
            state_mask: super::super::cells::STATE_MASK as usize,
            vec_ptr_off: slots_ptr_off,
            array_tag,
            tuple_tag,
            str_tag,
            payload_off,
            repr_off: vn_types::cell::HEADER_BYTES + std::mem::size_of::<HeapObj>(),
            disc_off,
            elems_ptr_off,
            elems_len_off,
            elems_cap_off,
            elems_owned_bit,
        }
    }
}
