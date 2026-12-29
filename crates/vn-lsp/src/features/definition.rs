use crate::document::{DocumentState, Place};
use crate::util::converters::zero_range;
use tower_lsp_f::lsp_types::{Definition, Location, Uri};
use vn_pipeline::Session;

pub fn build_goto_definition(
    state: &DocumentState,
    session: &Session,
    line: u32,
    col: u32,
) -> Option<Definition> {
    definition_of(state.places_at(session, line, col))
}

pub fn definition_of(places: Vec<Place>) -> Option<Definition> {
    let mut locations: Vec<Location> = places
        .into_iter()
        .filter_map(|place| {
            let uri = Uri::parse(&place.uri).ok()?;
            Some(Location::new(uri, zero_range(place.line, place.col)))
        })
        .collect();
    if locations.len() == 1 {
        return Some(Definition::Location(locations.swap_remove(0)));
    }
    (!locations.is_empty()).then_some(Definition::LocationList(locations))
}
