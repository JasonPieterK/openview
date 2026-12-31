//! The watchlist's pins and folders: what stands where, and what a drag does.

use crate::core::Symbol;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub name: String,
    pub symbols: Vec<Symbol>,
    pub shut: bool,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// A symbol: pinned, in folder `.1`, or neither.
    Row(Symbol, Option<usize>),
    /// The head of folder `.0`.
    Head(usize),
}

/// Where a dragged symbol is let go.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// The top of the list: it is pinned first.
    Top,
    /// The place of this row: pinned, in its folder or loose as that row is.
    Before(Symbol),
    /// Into folder `.0`.
    Into(usize),
}

/// The list from top to bottom: the pinned, the folders, then the rest. `all` is what the
/// list holds; pins and folders naming anything else keep it for later.
pub fn lines(all: &[Symbol], pins: &[Symbol], folders: &[Folder]) -> Vec<Line> {
    let mut out: Vec<Line> = pins.iter().filter(|s| all.contains(s)).map(|s| Line::Row(s.clone(), None)).collect();
    for (k, f) in folders.iter().enumerate() {
        out.push(Line::Head(k));
        if !f.shut {
            out.extend(f.symbols.iter().filter(|s| all.contains(s) && !pins.contains(s)).map(|s| Line::Row(s.clone(), Some(k))));
        }
    }
    out.extend(all.iter().filter(|s| !pins.contains(s) && !folders.iter().any(|f| f.symbols.contains(s))).map(|s| Line::Row(s.clone(), None)));
    out
}

/// Takes `held` to `spot`. `watch` is the person's own order of the loose ones.
pub fn drop(held: &Symbol, spot: &Spot, watch: &mut Vec<Symbol>, pins: &mut Vec<Symbol>, folders: &mut [Folder]) {
    if matches!(spot, Spot::Before(s) if s == held) {
        return;
    }
    // Which place it goes to, read before it leaves its own.
    let pinned = match spot {
        Spot::Top => true,
        Spot::Before(s) => pins.contains(s),
        Spot::Into(_) => false,
    };
    let folder = match spot {
        Spot::Into(k) => Some(*k),
        Spot::Before(s) if !pinned => folders.iter().position(|f| f.symbols.contains(s)),
        _ => None,
    };
    // Its place counted as it was, so that it can move down too.
    let at = |list: &[Symbol], s: &Symbol| list.iter().position(|x| x == s);
    if pinned {
        let to = match spot {
            Spot::Before(s) => at(pins, s).unwrap_or(0),
            _ => 0,
        };
        pins.retain(|s| s != held);
        pins.insert(to.min(pins.len()), held.clone());
        return;
    }
    pins.retain(|s| s != held);
    let to = match (spot, folder) {
        (Spot::Before(s), Some(k)) => at(&folders[k].symbols, s),
        (Spot::Before(s), None) => at(watch, s),
        _ => None,
    };
    for f in folders.iter_mut() {
        f.symbols.retain(|s| s != held);
    }
    match folder {
        Some(k) => {
            if let Some(f) = folders.get_mut(k) {
                f.symbols.insert(to.unwrap_or(f.symbols.len()).min(f.symbols.len()), held.clone());
            }
        }
        None => {
            if let (Some(to), Some(from)) = (to, at(watch, held)) {
                let row = watch.remove(from);
                watch.insert(to.min(watch.len()), row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Source;

    #[test]
    fn pins_stand_first_and_drags_move_between_the_places() {
        let s = |n: &str| Symbol::new(Source::Mt5, n);
        let all = [s("GOLD"), s("BTC"), s("OIL"), s("EUR")];
        let (mut watch, mut pins, mut folders) = (all.to_vec(), vec![s("GOLD")], vec![Folder { name: "fx".into(), ..Folder::default() }]);
        let names = |watch: &[Symbol], pins: &[Symbol], folders: &[Folder]| {
            lines(watch, pins, folders).into_iter().map(|l| match l {
                Line::Row(s, f) => format!("{}{}", s.name, f.map_or(String::new(), |k| format!("@{k}"))),
                Line::Head(k) => format!("[{}]", folders[k].name),
            }).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(&watch, &pins, &folders), "GOLD [fx] BTC OIL EUR");
        drop(&s("EUR"), &Spot::Into(0), &mut watch, &mut pins, &mut folders);
        assert_eq!(names(&watch, &pins, &folders), "GOLD [fx] EUR@0 BTC OIL");
        drop(&s("OIL"), &Spot::Top, &mut watch, &mut pins, &mut folders);
        assert_eq!(names(&watch, &pins, &folders), "OIL GOLD [fx] EUR@0 BTC");
        drop(&s("OIL"), &Spot::Before(s("GOLD")), &mut watch, &mut pins, &mut folders);
        drop(&s("GOLD"), &Spot::Before(s("BTC")), &mut watch, &mut pins, &mut folders);
        // Dragged downwards, it takes the place of the row it is on.
        assert_eq!(names(&watch, &pins, &folders), "OIL [fx] EUR@0 BTC GOLD");
        drop(&s("BTC"), &Spot::Before(s("EUR")), &mut watch, &mut pins, &mut folders);
        assert_eq!(names(&watch, &pins, &folders), "OIL [fx] BTC@0 EUR@0 GOLD");
        folders[0].shut = true;
        assert_eq!(names(&watch, &pins, &folders), "OIL [fx] GOLD");
    }
}
