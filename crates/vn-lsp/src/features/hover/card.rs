use tower_lsp_f::lsp_types::{Contents, Hover, MarkupContent, MarkupKind};
use vn_sem::semantic_info::ResolvedMemberKind;
use vn_sem::symbol::SymbolKind;
use vn_sem::types::DeclKind;

pub const STRUCT_LABEL: &str = "Estructura";

pub struct HoverCard {
    signature: String,
    rows: Vec<(&'static str, String)>,
    doc: Option<String>,
}

impl HoverCard {
    pub fn new(signature: String) -> Self {
        Self {
            signature,
            rows: Vec::new(),
            doc: None,
        }
    }

    pub fn kind(self, label: &str) -> Self {
        self.row("Símbolo", label.to_owned())
    }

    pub fn code_row(self, label: &'static str, value: &str) -> Self {
        if value.is_empty() {
            return self;
        }
        self.row(label, format!("`{value}`"))
    }

    pub fn row(mut self, label: &'static str, value: String) -> Self {
        if !value.is_empty() {
            self.rows.push((label, value));
        }
        self
    }

    pub fn doc(mut self, raw: Option<&str>) -> Self {
        let markdown = raw
            .map(|raw| vn_core::DocComment::parse(raw).to_markdown())
            .filter(|markdown| !markdown.is_empty());
        self.doc = markdown;
        self
    }

    pub fn render(self) -> String {
        let mut value = format!("```vn\n{}\n```", self.signature);
        if !self.rows.is_empty() {
            value.push_str("\n\n| | |\n|---|---|");
            for (label, text) in &self.rows {
                value.push_str(&format!("\n| **{label}** | {text} |"));
            }
        }
        if let Some(doc) = &self.doc {
            value.push_str("\n\n---\n");
            value.push_str(doc);
        }
        value
    }

    pub fn into_hover(self) -> Hover {
        Hover {
            contents: Contents::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: self.render(),
            }),
            range: None,
        }
    }
}

pub fn symbol_kind_label(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Var => "Variable",
        SymbolKind::Let => "Variable",
        SymbolKind::Const => "Constante",
        SymbolKind::Function => "Función",
        SymbolKind::Class => "Clase",
        SymbolKind::Interface => "Interfaz",
        SymbolKind::TypeAlias => "Alias de tipo",
        SymbolKind::Enum => "Enumeración",
        SymbolKind::Parameter => "Parámetro",
        SymbolKind::Property => "Propiedad",
        SymbolKind::Method => "Método",
        SymbolKind::TypeParameter => "Parámetro de tipo",
        SymbolKind::Namespace => "Espacio de nombres",
        SymbolKind::Extension => "Extensión",
        SymbolKind::EnumMember => "Variante de enumeración",
    }
}

pub fn member_kind_label(kind: ResolvedMemberKind, is_static: bool) -> &'static str {
    match kind {
        ResolvedMemberKind::Method if is_static => "Método estático",
        ResolvedMemberKind::Method => "Método",
        ResolvedMemberKind::StaticMethod => "Método estático",
        ResolvedMemberKind::ExtensionMethod => "Método de extensión",
        ResolvedMemberKind::Property if is_static => "Propiedad estática",
        ResolvedMemberKind::Property => "Propiedad",
        ResolvedMemberKind::StaticProperty => "Propiedad estática",
        ResolvedMemberKind::ExtensionProperty => "Propiedad de extensión",
        ResolvedMemberKind::Getter => "Getter",
        ResolvedMemberKind::Setter => "Setter",
        ResolvedMemberKind::EnumMember => "Variante de enumeración",
        ResolvedMemberKind::Constructor => "Constructor",
        ResolvedMemberKind::NestedType(DeclKind::Class) => "Clase anidada",
        ResolvedMemberKind::NestedType(DeclKind::Interface) => "Interfaz anidada",
        ResolvedMemberKind::NestedType(DeclKind::Namespace) => "Espacio de nombres anidado",
        ResolvedMemberKind::NestedType(DeclKind::Enum) => "Enumeración anidada",
    }
}
