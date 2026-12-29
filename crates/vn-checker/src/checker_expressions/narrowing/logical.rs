use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::stmts::assigned_targets::{assigned_in_expr, AssignedTargets};
use crate::checker::Checker;
use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::ast::ExprId;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn narrow_logical_and(
        &mut self,
        rec: &mut Recorder,
        left: ExprId,
        right: ExprId,
        bind: &BindResult,
        is_true_branch: bool,
        out: &mut Vec<(Place, Type)>,
    ) {
        if is_true_branch {
            let left_n = self.extract_narrowings(rec, left, bind, true);
            out.extend(self.still_standing(left_n, right, bind));
            out.extend(self.extract_narrowings(rec, right, bind, true));
        } else {
            let left_n = self.extract_narrowings(rec, left, bind, false);
            let right_n = self.extract_narrowings(rec, right, bind, false);
            out.extend(self.merge_alternative_narrowings(left_n, right_n));
        }
    }

    pub(crate) fn narrow_logical_or(
        &mut self,
        rec: &mut Recorder,
        left: ExprId,
        right: ExprId,
        bind: &BindResult,
        is_true_branch: bool,
        out: &mut Vec<(Place, Type)>,
    ) {
        if is_true_branch {
            let left_n = self.extract_narrowings(rec, left, bind, true);
            let right_n = self.extract_narrowings(rec, right, bind, true);
            out.extend(self.merge_alternative_narrowings(left_n, right_n));
        } else {
            let left_n = self.extract_narrowings(rec, left, bind, false);
            out.extend(self.still_standing(left_n, right, bind));
            out.extend(self.extract_narrowings(rec, right, bind, false));
        }
    }

    fn still_standing(
        &self,
        mut facts: Vec<(Place, Type)>,
        evaluated_after: ExprId,
        bind: &BindResult,
    ) -> Vec<(Place, Type)> {
        let mut targets = AssignedTargets::empty();
        assigned_in_expr(evaluated_after, self.ast_arena, &mut targets);
        if targets.runs_code {
            facts.retain(|(place, _)| {
                place.path.is_empty()
                    && !place
                        .root
                        .is_some_and(|root| bind.shared_writes.on_captured.contains(&root))
            });
        }
        facts
    }

    pub(crate) fn merge_alternative_narrowings(
        &mut self,
        left: Vec<(Place, Type)>,
        right: Vec<(Place, Type)>,
    ) -> Vec<(Place, Type)> {
        let first_per_symbol = |entries: Vec<(Place, Type)>| {
            let mut map: FxHashMap<Place, Type> = FxHashMap::default();
            for (place, ty) in entries {
                map.entry(place).or_insert(ty);
            }
            map
        };
        let right = first_per_symbol(right);
        let mut merged = Vec::new();
        let mut seen: FxHashSet<Place> = FxHashSet::default();
        for (place, _) in &left {
            if !seen.insert(place.clone()) {
                continue;
            }
            let first = left.iter().find(|(held, _)| held == place);
            if let (Some((_, left_ty)), Some(&right_ty)) = (first, right.get(place)) {
                merged.push((
                    place.clone(),
                    Type::union(
                        vec![*left_ty, right_ty],
                        &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                    ),
                ));
            }
        }
        merged
    }
}
