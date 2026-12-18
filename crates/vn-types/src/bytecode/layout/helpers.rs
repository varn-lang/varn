use super::*;

pub(super) const fn hi(word: usize) -> Byte {
    Byte {
        word,
        half: Half::Hi,
    }
}

pub(super) const fn lo(word: usize) -> Byte {
    Byte {
        word,
        half: Half::Lo,
    }
}

pub(super) fn r(at: Byte) -> Operand {
    Operand::Reg {
        at,
        access: Access::Read,
    }
}

pub(super) fn w(at: Byte) -> Operand {
    Operand::Reg {
        at,
        access: Access::Write,
    }
}

pub(super) fn k(word: usize, kind: ConstKind) -> Operand {
    Operand::Const { word, kind }
}

pub(super) fn imm(at: Byte, kind: ImmKind) -> Operand {
    Operand::Imm {
        at: At::Byte(at),
        kind,
    }
}

pub(super) fn imm_word(word: usize, kind: ImmKind) -> Operand {
    Operand::Imm {
        at: At::Word(word),
        kind,
    }
}

pub(super) fn run(start: Byte, count: usize, kind: RunKind) -> Operand {
    Operand::Run { start, count, kind }
}

pub(super) fn jump(word: usize, backward: bool) -> Operand {
    Operand::Jump { word, backward }
}

pub(super) fn fixed_field() -> Operand {
    imm_word(2, ImmKind::FieldSlot)
}

pub(super) fn field_offset() -> Operand {
    imm_word(3, ImmKind::FieldOffset)
}

pub(super) fn tag() -> Operand {
    imm(lo(1), ImmKind::Tag)
}
