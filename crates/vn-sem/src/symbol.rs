use crate::types::Type;
pub type SymbolId = usize;
use vn_core::ast::TypeNode;
use vn_core::Atom;
use vn_core::SourceRange;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SymbolKind {
    Var,
    Let,
    Const,
    Function,
    Class,
    Interface,
    TypeAlias,
    Enum,
    Parameter,
    Property,
    Method,
    TypeParameter,
    Namespace,
    Extension,
    EnumMember,
}

impl SymbolKind {
    pub const fn denotes_type(self) -> bool {
        match self {
            SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::TypeAlias
            | SymbolKind::Enum
            | SymbolKind::TypeParameter => true,
            SymbolKind::Var
            | SymbolKind::Let
            | SymbolKind::Const
            | SymbolKind::Function
            | SymbolKind::Parameter
            | SymbolKind::Property
            | SymbolKind::Method
            | SymbolKind::Namespace
            | SymbolKind::Extension
            | SymbolKind::EnumMember => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Var => "var  ",
            SymbolKind::Let => "let  ",
            SymbolKind::Const => "const",
            SymbolKind::Function => "fn   ",
            SymbolKind::Class => "class  ",
            SymbolKind::Interface => "interface",
            SymbolKind::TypeAlias => "type ",
            SymbolKind::Enum => "enum ",
            SymbolKind::Parameter => "param",
            SymbolKind::Property => "prop ",
            SymbolKind::Method => "method ",
            SymbolKind::TypeParameter => "type_param",
            SymbolKind::Namespace => "namespace   ",
            SymbolKind::Extension => "extension  ",
            SymbolKind::EnumMember => "enum_member",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Forward {
    pub module: std::sync::Arc<str>,
    pub symbol: std::sync::Arc<str>,
    pub args: u8,
    pub typed: Option<std::sync::Arc<str>>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Symbol {
    pub kind: SymbolKind,
    pub name: Atom,
    pub ty: Option<Type>,
    pub line: u32,
    pub col: u32,
    pub has_explicit_type: bool,
    pub is_async: bool,
    pub is_generator: bool,
    pub doc: Option<Atom>,
    pub type_params: Vec<Atom>,
    pub type_param_constraints: Vec<Option<Type>>,
    pub type_param_defaults: Vec<Option<Type>>,
    pub type_param_variances: Vec<Option<vn_core::ast::DeclaredVariance>>,
    pub decorated: bool,
    #[serde(default)]
    pub takes_type_args: bool,
    pub offset: u32,
    #[serde(default)]
    pub binding_origin: vn_core::ast::BindingOrigin,
    #[serde(skip)]
    pub full_range: vn_core::SourceRange,
    pub origin_module: Option<Atom>,
    pub re_export_path: Vec<Atom>,
    pub original_name: Option<Atom>,
    pub alias_node: Option<Box<TypeNode>>,
    pub alias_scope: crate::scope::ScopeId,
    #[serde(skip)]
    pub type_params_scope: Option<crate::scope::ScopeId>,
    pub slot_idx: Option<usize>,

    #[serde(default)]
    pub intrinsic_wire: Option<u8>,

    #[serde(default)]
    pub deprecated: Option<String>,

    #[serde(default)]
    pub replaced_by: Option<String>,

    #[serde(default)]
    pub is_pure: bool,

    #[serde(default)]
    pub force_inline: bool,

    #[serde(default)]
    pub throws: Vec<String>,

    #[serde(default)]
    pub is_test: bool,

    #[serde(default)]
    pub forward: Option<std::sync::Arc<Forward>>,

    #[serde(default)]
    pub decode_op: Option<std::sync::Arc<str>>,
}

impl Symbol {
    pub fn type_param_list(
        &self,
        interner: &vn_core::AtomInterner,
    ) -> Option<Vec<(Atom, Option<Type>)>> {
        match self.kind {
            SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::TypeAlias
            | SymbolKind::Enum => (!self.type_params.is_empty()).then(|| {
                self.type_params
                    .iter()
                    .map(|param| Atom::of(interner.resolve(*param)))
                    .zip(self.type_param_defaults.iter().copied())
                    .collect()
            }),
            SymbolKind::Var
            | SymbolKind::Let
            | SymbolKind::Const
            | SymbolKind::Function
            | SymbolKind::Parameter
            | SymbolKind::Property
            | SymbolKind::Method
            | SymbolKind::TypeParameter
            | SymbolKind::Namespace
            | SymbolKind::Extension
            | SymbolKind::EnumMember => None,
        }
    }

    pub fn is_generic_alias(&self) -> bool {
        self.alias_node.is_some()
    }
}

impl Symbol {
    pub fn new(kind: SymbolKind, name: Atom, line: u32) -> Self {
        Self {
            kind,
            name,
            ty: None,
            line,
            col: 0,
            has_explicit_type: false,
            is_async: false,
            is_generator: false,
            doc: None,
            type_params: Vec::new(),
            type_param_constraints: Vec::new(),
            type_param_defaults: Vec::new(),
            type_param_variances: Vec::new(),
            decorated: false,
            takes_type_args: false,
            offset: 0,
            binding_origin: vn_core::ast::BindingOrigin::Written,
            full_range: SourceRange::default(),
            origin_module: None,
            re_export_path: Vec::new(),
            original_name: None,
            alias_node: None,
            alias_scope: 0,
            type_params_scope: None,
            slot_idx: None,
            intrinsic_wire: None,
            deprecated: None,
            replaced_by: None,
            is_pure: false,
            force_inline: false,
            throws: Vec::new(),
            is_test: false,
            forward: None,
            decode_op: None,
        }
    }

    pub fn with_type(mut self, ty: Type) -> Self {
        self.ty = Some(ty);
        self
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SymbolArena {
    symbols: Vec<Symbol>,
}

impl SymbolArena {
    pub fn push(&mut self, symbol: Symbol) -> SymbolId {
        let id = self.symbols.len();
        self.symbols.push(symbol);
        id
    }

    pub fn get(&self, id: SymbolId) -> &Symbol {
        &self.symbols[id]
    }

    pub fn get_mut(&mut self, id: SymbolId) -> &mut Symbol {
        &mut self.symbols[id]
    }

    pub fn all(&self) -> &[Symbol] {
        &self.symbols
    }

    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    pub fn find_id_by_name_and_line(&self, name: Atom, line: u32) -> Option<SymbolId> {
        self.symbols
            .iter()
            .position(|s| s.name == name && s.line == line)
    }
}
