use super::*;

pub struct TypeDisplay<'t> {
    ty: Type,
    table: &'t CheckerTyTable,
    interner: &'t vn_core::AtomInterner,
    located: bool,
}

impl Type {
    pub fn display<'t>(
        &self,
        table: &'t CheckerTyTable,
        interner: &'t vn_core::AtomInterner,
    ) -> TypeDisplay<'t> {
        TypeDisplay {
            ty: *self,
            table,
            interner,
            located: false,
        }
    }

    pub fn display_pair<'t>(
        &self,
        other: &Type,
        table: &'t CheckerTyTable,
        interner: &'t vn_core::AtomInterner,
    ) -> (TypeDisplay<'t>, TypeDisplay<'t>) {
        let mut one = self.display(table, interner);
        let mut two = other.display(table, interner);
        let namesakes = self.0 != other.0 && one.to_string() == two.to_string();
        one.located = namesakes;
        two.located = namesakes;
        (one, two)
    }
}

impl<'t> TypeDisplay<'t> {
    fn child(&self, id: CheckerTyId) -> TypeDisplay<'t> {
        TypeDisplay {
            ty: Type::resolved(id),
            table: self.table,
            interner: self.interner,
            located: self.located,
        }
    }

    fn home(&self, f: &mut fmt::Formatter<'_>, origin: Option<vn_core::Atom>) -> fmt::Result {
        match origin.filter(|_| self.located) {
            Some(module) => write!(
                f,
                " ({})",
                vn_core::paths::portable_path(&self.name(module))
            ),
            None => Ok(()),
        }
    }

    fn path(&self, atom: vn_core::Atom) -> String {
        self.name(atom).replace(
            vn_core::TokenKind::ColonColon.as_str(),
            vn_core::TokenKind::Dot.as_str(),
        )
    }

    fn name(&self, atom: vn_core::Atom) -> std::borrow::Cow<'t, str> {
        match self
            .interner
            .try_resolve(atom)
            .or_else(|| self.table.name(atom))
        {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(format!("<stale:{atom:?}>")),
        }
    }
}

impl fmt::Display for TypeDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let table = self.table;
        match table.get(self.ty.0) {
            TypeKind::Primitive(p) => write!(f, "{}", p.name()),
            TypeKind::Literal(l) => match l {
                vn_core::TypeLiteral::Int(v) => write!(f, "{v}"),
                vn_core::TypeLiteral::Str(a) => write!(f, "{:?}", self.name(a)),
                vn_core::TypeLiteral::Bool(v) => write!(f, "{v}"),
                vn_core::TypeLiteral::Char(v) => write!(f, "{v:?}"),
            },
            TypeKind::This => f.write_str(vn_core::TokenKind::This.as_str()),
            TypeKind::Array(t) => match table.get(t) {
                TypeKind::Union(_) | TypeKind::Fn(_) => {
                    write!(f, "({})[]", self.child(t))
                }
                TypeKind::Primitive(_)
                | TypeKind::Unique(..)
                | TypeKind::Literal(_)
                | TypeKind::This
                | TypeKind::Array(_)
                | TypeKind::Tuple(_)
                | TypeKind::Named(..)
                | TypeKind::Generic(..)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => write!(f, "{}[]", self.child(t)),
            },
            TypeKind::Union(list) => {
                let members: Vec<CheckerTyId> = table.get_list(list).to_vec();
                let non_null: Vec<CheckerTyId> = members
                    .iter()
                    .filter(|m| !Type::resolved(**m).is_nullable(table))
                    .copied()
                    .collect();
                if non_null.len() == 1 && non_null.len() < members.len() {
                    return write!(f, "{}?", self.child(non_null[0]));
                }
                for (i, m) in members.iter().enumerate() {
                    if i > 0 {
                        write!(f, " | ")?;
                    }
                    write!(f, "{}", self.child(*m))?;
                }
                Ok(())
            }
            TypeKind::Unique(name, _, _) => write!(f, "{}", self.path(name)),
            TypeKind::Named(name, origin) => {
                let name_str = self.name(name);
                if name_str == "*" {
                    if let Some(orig) = origin {
                        write!(f, "namespace {}", self.name(orig))
                    } else {
                        write!(f, "namespace")
                    }
                } else {
                    write!(f, "{}", self.path(name))?;
                    self.home(f, origin)
                }
            }
            TypeKind::Generic(name, args, origin) => {
                write!(f, "{}<", self.path(name))?;
                for (i, arg) in table.get_list(args).iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", self.child(*arg))?;
                }
                write!(f, ">")?;
                self.home(f, origin)
            }
            TypeKind::Fn(fid) => {
                let ft = table.get_function(fid);
                write!(f, "(")?;
                for (i, p) in ft.params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    if let Some(name) = &p.name {
                        let prefix = if p.is_rest { "..." } else { "" };
                        write!(f, "{prefix}{name}: ")?;
                    } else if p.is_rest {
                        write!(f, "...")?;
                    }
                    write!(f, "{}", self.child(p.ty))?;
                    if p.optional {
                        write!(f, "?")?;
                    }
                }
                write!(f, ") => {}", self.child(ft.return_type))
            }
            TypeKind::Record(mid) | TypeKind::Interface(mid) => {
                let contract = matches!(table.get(self.ty.0), TypeKind::Interface(_));
                write!(f, "{{ ")?;
                for (i, m) in table.get_object_members(mid).iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    match m {
                        ObjectTypeMember::Property {
                            name,
                            ty,
                            optional,
                            readonly,
                        } => {
                            if contract && !*readonly {
                                write!(f, "mut ")?;
                            } else if !contract && *readonly {
                                write!(f, "readonly ")?;
                            }
                            let shown = self.child(*ty).to_string();
                            if *optional {
                                let present = shown.strip_suffix('?').unwrap_or(&shown);
                                write!(f, "{name}?: {present}")?;
                            } else {
                                write!(f, "{name}: {shown}")?;
                            }
                        }
                        ObjectTypeMember::Method {
                            name,
                            params,
                            return_type,
                            optional,
                            ..
                        } => {
                            write!(f, "{}{}(", name, if *optional { "?" } else { "" })?;
                            for (j, p) in params.iter().enumerate() {
                                if j > 0 {
                                    write!(f, ", ")?;
                                }
                                if let Some(pname) = &p.name {
                                    write!(f, "{pname}: ")?;
                                }
                                write!(f, "{}", self.child(p.ty))?;
                                if p.optional {
                                    write!(f, "?")?;
                                }
                            }
                            write!(f, "): {}", self.child(*return_type))?;
                        }
                        ObjectTypeMember::Callable {
                            params,
                            return_type,
                            is_arrow: _,
                        } => {
                            write!(f, "(")?;
                            for (j, p) in params.iter().enumerate() {
                                if j > 0 {
                                    write!(f, ", ")?;
                                }
                                write!(f, "{}", self.child(p.ty))?;
                            }
                            write!(f, "): {}", self.child(*return_type))?;
                        }
                    }
                }
                write!(f, " }}")
            }
            TypeKind::Tuple(list) if table.get_list(list).is_empty() => write!(f, "[]"),
            TypeKind::Tuple(list) => {
                write!(f, "[")?;
                let members = table.get_list(list);
                for (i, m) in members.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", self.child(*m))?;
                }
                write!(f, "]")
            }
            TypeKind::EnumVariant { .. } => write!(f, "enum variant"),
            TypeKind::TypePredicate {
                parameter_name,
                target_type,
                asserts,
            } => {
                if asserts {
                    write!(f, "{} ", vn_core::well_known::ASSERTS)?;
                }
                write!(
                    f,
                    "{} is {}",
                    self.name(parameter_name),
                    self.child(target_type)
                )
            }
        }
    }
}
