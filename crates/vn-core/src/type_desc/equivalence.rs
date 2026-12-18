use super::TypeDesc;

#[derive(Clone)]
struct Place<'a> {
    desc: &'a TypeDesc,
    binders: Vec<&'a TypeDesc>,
}

impl<'a> Place<'a> {
    fn child(&self, desc: &'a TypeDesc) -> Place<'a> {
        Place {
            desc,
            binders: self.binders.clone(),
        }
    }

    fn inside(&self, desc: &'a TypeDesc) -> Place<'a> {
        let mut binders = self.binders.clone();
        binders.push(self.desc);
        Place { desc, binders }
    }
}

type Assumed = Vec<(*const TypeDesc, *const TypeDesc)>;

impl TypeDesc {
    pub fn equivalent(&self, other: &TypeDesc) -> bool {
        let root = |desc| Place {
            desc,
            binders: Vec::new(),
        };
        same(&root(self), &root(other), &mut Vec::new())
    }
}

fn alternatives<'a>(
    place: Place<'a>,
    expanded: &mut Vec<*const TypeDesc>,
    out: &mut Vec<Place<'a>>,
) {
    match place.desc {
        TypeDesc::Union(members) => {
            if expanded.contains(&std::ptr::from_ref(place.desc)) {
                return;
            }
            expanded.push(std::ptr::from_ref(place.desc));
            for member in members {
                let mut inner = place.child(member);
                inner.binders.push(place.desc);
                alternatives(inner, expanded, out);
            }
        }
        TypeDesc::Nullable(inner) => {
            out.push(place.child(&TypeDesc::Null));
            alternatives(place.child(inner), expanded, out);
        }
        TypeDesc::Enclosing { up, .. } => {
            let target = place.binders.len().checked_sub(*up as usize + 1);
            match target {
                Some(at) => {
                    let target = Place {
                        desc: place.binders[at],
                        binders: place.binders[..at].to_vec(),
                    };
                    alternatives(target, expanded, out);
                }
                None => out.push(place),
            }
        }
        TypeDesc::Object(_)
        | TypeDesc::Interface { .. }
        | TypeDesc::Any
        | TypeDesc::Erased
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Num(_)
        | TypeDesc::Bool
        | TypeDesc::Char
        | TypeDesc::Str
        | TypeDesc::Bytes
        | TypeDesc::Decimal
        | TypeDesc::BigInt
        | TypeDesc::Callable { .. }
        | TypeDesc::Handle { .. }
        | TypeDesc::Kind(_)
        | TypeDesc::Array(_)
        | TypeDesc::Map(..)
        | TypeDesc::Set(_)
        | TypeDesc::Tuple(_)
        | TypeDesc::Class { .. }
        | TypeDesc::Enum { .. }
        | TypeDesc::Null
        | TypeDesc::Args { .. }
        | TypeDesc::Param { .. }
        | TypeDesc::Instance(_) => out.push(place),
    }
}

fn same(left: &Place, right: &Place, assumed: &mut Assumed) -> bool {
    let pair = (
        std::ptr::from_ref(left.desc),
        std::ptr::from_ref(right.desc),
    );
    if assumed.contains(&pair) {
        return true;
    }
    assumed.push(pair);
    let (mut lefts, mut rights) = (Vec::new(), Vec::new());
    alternatives(left.clone(), &mut Vec::new(), &mut lefts);
    alternatives(right.clone(), &mut Vec::new(), &mut rights);
    let mut found = |l: &Place, r: &Place| {
        let held = assumed.len();
        let holds = same_shape(l, r, assumed);
        if !holds {
            assumed.truncate(held);
        }
        holds
    };
    lefts.iter().all(|l| rights.iter().any(|r| found(l, r)))
        && rights.iter().all(|r| lefts.iter().any(|l| found(l, r)))
}

fn same_shape(left: &Place, right: &Place, assumed: &mut Assumed) -> bool {
    let at = |l, r, assumed: &mut Assumed| same(&left.child(l), &right.child(r), assumed);
    let within = |l, r, assumed: &mut Assumed| same(&left.inside(l), &right.inside(r), assumed);
    match left.desc {
        TypeDesc::Array(l) => {
            matches!(right.desc, TypeDesc::Array(r) if at(l, r, assumed))
        }
        TypeDesc::Set(l) => matches!(right.desc, TypeDesc::Set(r) if at(l, r, assumed)),
        TypeDesc::Callable {
            params: lp,
            ret: lr,
        } => matches!(
            right.desc,
            TypeDesc::Callable { params: rp, ret: rr } if at(lp, rp, assumed) && at(lr, rr, assumed)
        ),
        TypeDesc::Handle {
            kind: lk,
            element: le,
        } => matches!(
            right.desc,
            TypeDesc::Handle { kind: rk, element: re } if lk == rk && at(le, re, assumed)
        ),
        TypeDesc::Map(lk, lv) => matches!(
            right.desc,
            TypeDesc::Map(rk, rv) if at(lk, rk, assumed) && at(lv, rv, assumed)
        ),
        TypeDesc::Tuple(l) => matches!(
            right.desc,
            TypeDesc::Tuple(r)
                if l.len() == r.len() && l.iter().zip(r).all(|(l, r)| at(l, r, assumed))
        ),
        TypeDesc::Instance(l) => matches!(
            right.desc,
            TypeDesc::Instance(r)
                if l.len() == r.len()
                    && l.iter().zip(r).all(|(l, r)| {
                        l.owner == r.owner
                            && l.args.len() == r.args.len()
                            && l.args.iter().zip(&r.args).all(|(l, r)| at(l, r, assumed))
                    })
        ),
        TypeDesc::Interface { key: l, .. } => matches!(
            right.desc,
            TypeDesc::Interface { key: r, .. } if l == r
        ),
        TypeDesc::Object(l) => matches!(
            (left.desc, right.desc),
            (TypeDesc::Object(_), TypeDesc::Object(r))
                if l.len() == r.len()
                    && l.iter().zip(r).all(|(l, r)| {
                        l.name == r.name
                            && l.optional == r.optional
                            && l.readonly == r.readonly
                            && within(&l.ty, &r.ty, assumed)
                    })
        ),
        TypeDesc::Class {
            witness: lw,
            name: ln,
            level: ll,
            args: la,
            fields: l,
        } => matches!(
            right.desc,
            TypeDesc::Class { witness: rw, name: rn, level: rl, args: ra, fields: r }
                if lw == rw
                    && ln == rn
                    && ll == rl
                    && la.len() == ra.len()
                    && la.iter().zip(ra).all(|(l, r)| at(l, r, assumed))
                    && l.len() == r.len()
                    && l.iter().zip(r).all(|(l, r)| {
                        l.name == r.name
                            && l.optional == r.optional
                            && l.readonly == r.readonly
                            && within(&l.ty, &r.ty, assumed)
                    })
        ),
        TypeDesc::Enum {
            witness: lw,
            name: ln,
            args: la,
        } => matches!(
            right.desc,
            TypeDesc::Enum { witness: rw, name: rn, args: ra }
                if lw == rw
                    && ln == rn
                    && la.len() == ra.len()
                    && la.iter().zip(ra).all(|(l, r)| at(l, r, assumed))
        ),
        TypeDesc::Any
        | TypeDesc::Erased
        | TypeDesc::Literal(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Num(_)
        | TypeDesc::Bool
        | TypeDesc::Char
        | TypeDesc::Str
        | TypeDesc::Bytes
        | TypeDesc::Decimal
        | TypeDesc::BigInt
        | TypeDesc::Kind(_)
        | TypeDesc::Null
        | TypeDesc::Args { .. }
        | TypeDesc::Param { .. }
        | TypeDesc::Union(_)
        | TypeDesc::Nullable(_)
        | TypeDesc::Enclosing { .. } => left.desc == right.desc,
    }
}
