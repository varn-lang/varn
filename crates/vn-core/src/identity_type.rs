use crate::Atom;

crate::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum IdentityType {
        ClassRef => "ClassRef",
    }
}

impl IdentityType {
    pub const fn module(self) -> &'static str {
        match self {
            Self::ClassRef => "std:reflect/meta",
        }
    }

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        Self::ALL
            .into_iter()
            .find(|c| Atom::of_const(c.name()) == name && Atom::of_const(c.module()) == origin)
    }
}
