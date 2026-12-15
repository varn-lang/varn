use std::collections::{BTreeMap, BTreeSet};

use crate::ContractTy;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Method,
    Getter,
    StaticMethod,
    StaticGetter,
    Constructor,
    Property,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: ContractTy,
    pub optional: bool,
    pub rest: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub symbol: String,
    pub kind: Kind,
    pub params: Vec<Param>,
    pub ret: ContractTy,
    pub throws: Vec<String>,
    pub capability: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassContract {
    pub extends: Option<String>,
    pub members: Vec<Member>,
    pub is_struct: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModuleContract {
    pub classes: BTreeMap<String, ClassContract>,
    pub enums: BTreeSet<String>,
    pub plain_enums: BTreeSet<String>,
    pub functions: Vec<Member>,
    pub exports: Vec<String>,
    pub code_exports: Vec<String>,
    pub has_code: bool,
}

impl ModuleContract {
    pub fn native_keys(&self) -> BTreeSet<(String, String)> {
        let mut keys = BTreeSet::new();
        for function in &self.functions {
            keys.insert((String::new(), function.symbol.clone()));
        }
        for name in &self.enums {
            keys.insert((String::new(), name.clone()));
        }
        for (class, contract) in &self.classes {
            keys.insert((String::new(), class.clone()));
            for member in &contract.members {
                match member.kind {
                    Kind::Method
                    | Kind::Getter
                    | Kind::StaticMethod
                    | Kind::StaticGetter
                    | Kind::Constructor => {
                        keys.insert((class.clone(), member.symbol.clone()));
                    }
                    Kind::Function | Kind::Property => {}
                }
            }
        }
        keys
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractError {
    Unparsable(String),
    BadDecorator(String),
}

impl std::fmt::Display for ContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unparsable(reason) | Self::BadDecorator(reason) => f.write_str(reason),
        }
    }
}
