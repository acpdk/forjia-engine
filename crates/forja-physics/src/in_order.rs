use std::collections::BTreeMap;
use std::collections::btree_map::IterMut;
use std::iter::Peekable;

/// Finds what a map has by names that come in alphabetical order, as the solids of a game do. It
/// walks the map once, instead of searching the whole of it for each name.
pub(crate) struct InOrder<'a, T>(Peekable<IterMut<'a, String, T>>);

impl<'a, T> InOrder<'a, T> {
    pub(crate) fn of(map: &'a mut BTreeMap<String, T>) -> Self {
        Self(map.iter_mut().peekable())
    }

    /// Nothing for a name that is not in the map, or that comes before one already asked for.
    pub(crate) fn find(&mut self, name: &str) -> Option<&'a mut T> {
        while self.0.next_if(|(other, _)| other.as_str() < name).is_some() {}
        self.0.next_if(|(other, _)| other.as_str() == name).map(|(_, found)| found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_name_whatever_is_missing_on_either_side() {
        let names = ["ball", "box", "box-10", "box-2", "door"];
        let mut map: BTreeMap<String, usize> =
            names.iter().enumerate().map(|(n, name)| (name.to_string(), n)).collect();
        let mut found = InOrder::of(&mut map);
        let asked = ["apple", "ball", "box-10", "box-1000", "box-2", "door", "wall"];
        let found = asked.map(|name| found.find(name).copied());
        assert_eq!(found, [None, Some(0), Some(2), None, Some(3), Some(4), None]);
    }
}
