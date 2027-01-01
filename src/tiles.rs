//! The window's cards: tools at the left, order ticket and watchlist at the right, positions along the
//! bottom, charts in the room between. The places are fixed; only their sizes change.
//! A split shares its room between its children, so no card can ever lie over another.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Card {
    Chart(u8),
    Watch,
    /// Cards of their own until version 0.1; read from old files, then dropped by `settled`.
    News,
    Indicators,
    Trade,
    Tools,
    /// The order ticket.
    Order,
}

/// Every card. A tree holds each of them exactly once; hidden ones take no room.
pub const CARDS: [Card; 8] = [Card::Chart(0), Card::Chart(1), Card::Chart(2), Card::Chart(3), Card::Watch, Card::Trade, Card::Tools, Card::Order];

impl Card {
    /// The smallest it is worth being, wide and tall.
    pub fn min(self) -> [f32; 2] {
        match self {
            Card::Chart(_) => [240.0, 180.0],
            Card::Watch | Card::News | Card::Indicators => [200.0, 90.0],
            Card::Trade => [320.0, 90.0],
            Card::Tools => [40.0, 40.0],
            Card::Order => [240.0, 90.0],
        }
    }
}

/// The share `standard` gives positions and history when it lies along the bottom or top,
/// and the most it takes of a tall screen until the person drags its edge.
const TRADE_FLAT: f32 = 190.0;
const TRADE_HIGH: f32 = 260.0;
/// The room between two cards.
pub const GAP: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    /// One place. It holds one card; old files may name more, kept as tabs then.
    Cards { cards: Vec<Card>, on: usize },
    /// Children side by side, or one under another when `down`.
    Split { down: bool, kids: Vec<Kid> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kid {
    /// Its part of the split's room, against the other children's.
    pub share: f32,
    pub node: Node,
}

/// Left, top, right, bottom.
pub type Area = [f32; 4];

/// A place on screen and what is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub area: Area,
    pub on: Card,
}

/// The line between two cards that can be dragged to resize them.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub area: Area,
    /// The cards are above and below it.
    pub down: bool,
    /// The split it belongs to, and the children on each side.
    pub path: Vec<usize>,
    pub kids: [usize; 2],
    /// Their size now and at the least, along the split.
    pub size: [f32; 2],
    pub min: [f32; 2],
}

/// How far each card is shown: 0 hidden, 1 fully.
type Open<'a> = &'a dyn Fn(Card) -> f32;
/// The set thickness of a card that has one, standing and lying: the tools, and a card
/// folded to a strip.
type Strip<'a> = &'a dyn Fn(Card) -> Option<[f32; 2]>;

fn only(card: Card) -> Node {
    Node::Cards { cards: vec![card], on: 0 }
}

fn split(down: bool, kids: Vec<(f32, Node)>) -> Node {
    Node::Split { down, kids: kids.into_iter().map(|(share, node)| Kid { share, node }).collect() }
}

impl Node {
    /// The arrangement: four charts in a grid, and the parts around them.
    pub fn standard() -> Node {
        let row = |a, b| split(false, vec![(1.0, only(Card::Chart(a))), (1.0, only(Card::Chart(b)))]);
        let charts = split(true, vec![(1.0, row(0, 1)), (1.0, row(2, 3))]);
        // Shares are the pixels of a usual window, so they come out near these sizes.
        let right = split(false, vec![(1120.0, charts), (270.0, only(Card::Order)), (270.0, only(Card::Watch))]);
        let above = split(false, vec![(1.0, only(Card::Tools)), (1.0, right)]);
        split(true, vec![(630.0, above), (TRADE_FLAT, only(Card::Trade))])
    }

    /// The same splits with the same cards, whatever the sizes.
    fn like(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Cards { cards: a, .. }, Node::Cards { cards: b, .. }) => a == b,
            (Node::Split { down: a, kids: x }, Node::Split { down: b, kids: y }) => a == b && x.len() == y.len() && x.iter().zip(y).all(|(m, n)| m.node.like(&n.node)),
            _ => false,
        }
    }

    /// A saved tree in today's fixed arrangement. It keeps its sizes where nothing had been
    /// moved; one with cards elsewhere, from when they could be, starts afresh.
    pub fn settled(mut self) -> Node {
        let standard = Node::standard();
        self.drop_old();
        self.add_order();
        self.order_first();
        if self.like(&standard) && self.valid() { self } else { standard }
    }

    fn leaves<'a>(&'a self, out: &mut Vec<&'a [Card]>) {
        match self {
            Node::Cards { cards, .. } => out.push(cards),
            Node::Split { kids, .. } => kids.iter().for_each(|k| k.node.leaves(out)),
        }
    }

    /// Whether a saved tree can be used: every card once, and nothing broken.
    pub fn valid(&self) -> bool {
        fn sound(n: &Node, depth: usize) -> bool {
            depth < 24
                && match n {
                    Node::Cards { cards, on } => *on < cards.len(),
                    Node::Split { kids, .. } => kids.len() > 1 && kids.iter().all(|k| k.share.is_finite() && k.share > 0.0 && sound(&k.node, depth + 1)),
                }
        }
        let mut all = Vec::new();
        self.leaves(&mut all);
        let cards: Vec<Card> = all.into_iter().flatten().copied().collect();
        sound(self, 0) && cards.len() == CARDS.len() && CARDS.iter().all(|c| cards.contains(c))
    }

    /// Leave only the cards there are now.
    fn drop_old(&mut self) {
        match self {
            Node::Cards { cards, on } => {
                cards.retain(|c| CARDS.contains(c));
                *on = 0;
            }
            Node::Split { kids, .. } => kids.iter_mut().for_each(|k| k.node.drop_old()),
        }
    }

    /// A tree from before the order ticket gets it, left of the watchlist.
    fn add_order(&mut self) {
        let mut all = Vec::new();
        self.leaves(&mut all);
        if !all.into_iter().flatten().any(|c| *c == Card::Order) {
            self.beside_watch();
        }
    }

    fn beside_watch(&mut self) {
        let Node::Split { down, kids } = self else { return };
        match kids.iter().position(|k| k.node == only(Card::Watch)) {
            Some(at) if !*down => kids.insert(at, Kid { share: 270.0, node: only(Card::Order) }),
            _ => kids.iter_mut().for_each(|k| k.node.beside_watch()),
        }
    }

    /// The watchlist and the ticket once stood the other way round; they change places,
    /// each keeping its width.
    fn order_first(&mut self) {
        let Node::Split { down, kids } = self else { return };
        let find = |c| kids.iter().position(|k| k.node == only(c));
        match (find(Card::Watch), find(Card::Order)) {
            (Some(watch), Some(order)) if !*down && watch < order => kids.swap(watch, order),
            _ => kids.iter_mut().for_each(|k| k.node.order_first()),
        }
    }

    /// Drag a seam by `by` pixels; neither side goes under its smallest.
    pub fn resize(&mut self, seam: &Seam, by: f32) {
        let mut node = self;
        for &i in &seam.path {
            let Node::Split { kids, .. } = node else { return };
            let Some(kid) = kids.get_mut(i) else { return };
            node = &mut kid.node;
        }
        let Node::Split { kids, .. } = node else { return };
        let [a, b] = seam.kids;
        if b >= kids.len() {
            return;
        }
        let room = seam.size[0] + seam.size[1];
        let (low, high) = (seam.min[0].min(seam.size[0]), room - seam.min[1].min(seam.size[1]));
        let first = (seam.size[0] + by).clamp(low, high.max(low));
        let shares = kids[a].share + kids[b].share;
        if room > 0.0 && first > 0.0 && first < room {
            kids[a].share = shares * first / room;
            kids[b].share = shares - kids[a].share;
        }
    }

    /// Lay the cards into `area`. `open` is in between 0 and 1 while a card slides in or out.
    pub fn solve(&self, area: Area, open: Open, strip: Strip) -> (Vec<Spot>, Vec<Seam>) {
        let (mut spots, mut seams) = (Vec::new(), Vec::new());
        self.lay(area, open, strip, &mut Vec::new(), &mut spots, &mut seams);
        (spots, seams)
    }

    fn open(&self, open: Open) -> f32 {
        match self {
            Node::Cards { cards, .. } => cards.iter().fold(0.0_f32, |m, &c| m.max(open(c))),
            Node::Split { kids, .. } => kids.iter().fold(0.0_f32, |m, k| m.max(k.node.open(open))),
        }
        .clamp(0.0, 1.0)
    }

    /// Its set thickness along one way, when all it shows is one strip.
    fn fixed(&self, down: bool, open: Open, strip: Strip) -> Option<f32> {
        match self {
            Node::Cards { cards, .. } => cards.first().and_then(|&c| strip(c)).map(|t| t[usize::from(down)]),
            Node::Split { kids, .. } => {
                let mut shown = kids.iter().filter(|k| k.node.open(open) > 0.0);
                let only = shown.next()?;
                shown.next().is_none().then(|| only.node.fixed(down, open, strip))?
            }
        }
    }

    /// The least room along one way.
    fn least(&self, down: bool, open: Open, strip: Strip) -> f32 {
        match self {
            Node::Cards { cards, .. } => cards.iter().filter(|&&c| open(c) > 0.0).fold(0.0, |m, &c| m.max(strip(c).unwrap_or(c.min())[usize::from(down)] * open(c).min(1.0))),
            Node::Split { down: d, kids } => {
                let each = kids.iter().map(|k| k.node.least(down, open, strip));
                if *d == down { each.sum() } else { each.fold(0.0, f32::max) }
            }
        }
    }

    fn lay(&self, area: Area, open: Open, strip: Strip, path: &mut Vec<usize>, spots: &mut Vec<Spot>, seams: &mut Vec<Seam>) {
        match self {
            Node::Cards { cards, .. } => {
                if let Some(&on) = cards.iter().find(|&&c| open(c) > 0.0) {
                    spots.push(Spot { area, on });
                }
            }
            Node::Split { down, kids } => {
                let down = *down;
                let axis = usize::from(down);
                let shown: Vec<(usize, &Kid, f32)> = kids.iter().enumerate().map(|(i, k)| (i, k, k.node.open(open))).filter(|k| k.2 > 0.0).collect();
                if shown.is_empty() {
                    return;
                }
                let gap: Vec<f32> = shown.iter().enumerate().map(|(n, k)| if n == 0 { 0.0 } else { GAP * k.2 }).collect();
                let length = (area[axis + 2] - area[axis] - gap.iter().sum::<f32>()).max(0.0);
                let fixed: Vec<Option<f32>> = shown.iter().map(|k| k.1.node.fixed(down, open, strip).map(|t| t * k.2)).collect();
                let least: Vec<f32> = shown.iter().map(|k| k.1.node.least(down, open, strip)).collect();
                let mut shares: Vec<f32> = shown.iter().map(|k| k.1.share * k.2).collect();
                // A trade card that was never resized stays low on a tall screen: the chart wants the height.
                let low = |k: &Kid| k.share == TRADE_FLAT && matches!(&k.node, Node::Cards { cards, .. } if cards.contains(&Card::Trade));
                if let Some(n) = shown.iter().position(|k| down && low(k.1)) {
                    let (all, want) = (shares.iter().sum::<f32>(), TRADE_HIGH * shown[n].2);
                    if length * shares[n] / all > want {
                        shares[n] = (all - shares[n]) * want / (length - want);
                    }
                }
                let size = share_out(length, &shares, &fixed, &least);
                let mut from = area[axis];
                for (n, (i, kid, _)) in shown.iter().enumerate() {
                    if n > 0 {
                        // A strip of set thickness has no edge to drag.
                        if fixed[n - 1].is_none() && fixed[n].is_none() {
                            let mut line = area;
                            (line[axis], line[axis + 2]) = (from, from + gap[n]);
                            seams.push(Seam { area: line, down, path: path.clone(), kids: [shown[n - 1].0, *i], size: [size[n - 1], size[n]], min: [least[n - 1], least[n]] });
                        }
                        from += gap[n];
                    }
                    let mut part = area;
                    (part[axis], part[axis + 2]) = (from, from + size[n]);
                    path.push(*i);
                    kid.node.lay(part, open, strip, path, spots, seams);
                    path.pop();
                    from += size[n];
                }
            }
        }
    }
}

/// Split `length` by shares: strips keep their thickness and no one goes under its
/// least while there is room. The sizes are never negative and never add to more.
fn share_out(length: f32, shares: &[f32], fixed: &[Option<f32>], least: &[f32]) -> Vec<f32> {
    let strips: f32 = fixed.iter().flatten().sum();
    let scale = if strips > length { length / strips } else { 1.0 };
    let mut size: Vec<f32> = fixed.iter().map(|f| f.map_or(0.0, |f| f * scale)).collect();
    let mut left = (length - strips * scale).max(0.0);
    let mut open: Vec<usize> = (0..shares.len()).filter(|&i| fixed[i].is_none()).collect();
    let need: f32 = open.iter().map(|&i| least[i]).sum();
    if need >= left {
        for &i in &open {
            size[i] = if need > 0.0 { left * least[i] / need } else { 0.0 };
        }
        return size;
    }
    loop {
        let all: f32 = open.iter().map(|&i| shares[i]).sum();
        let small: Vec<usize> = open.iter().copied().filter(|&i| left * shares[i] / all < least[i]).collect();
        if small.is_empty() {
            for &i in &open {
                size[i] = left * shares[i] / all;
            }
            break;
        }
        for &i in &small {
            size[i] = least[i];
            left = (left - least[i]).max(0.0);
        }
        open.retain(|i| !small.contains(i));
        if open.is_empty() {
            break;
        }
    }
    // Only strips shown: the last one takes what is over, so no hole is left.
    if fixed.iter().all(Option::is_some) {
        if let Some(last) = size.last_mut() {
            *last += left;
        }
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: Card) -> f32 {
        1.0
    }

    fn strips(c: Card) -> Option<[f32; 2]> {
        match c {
            Card::Tools => Some([46.0, 40.0]),
            Card::Order => Some([276.0; 2]),
            _ => None,
        }
    }

    fn one_chart(c: Card) -> f32 {
        if matches!(c, Card::Chart(1..) | Card::Order) { 0.0 } else { 1.0 }
    }

    fn at(tree: &Node, window: Area, open: Open, strip: Strip, card: Card) -> Area {
        tree.solve(window, open, strip).0.iter().find(|s| s.on == card).unwrap().area
    }

    #[test]
    fn a_tall_screen_keeps_positions_low() {
        let high = |screen: f32| {
            let a = at(&Node::standard(), [0.0, 0.0, 1080.0, screen], &one_chart, &strips, Card::Trade);
            a[3] - a[1]
        };
        assert!(high(1840.0) <= 260.5, "{}", high(1840.0));
        // A usual window keeps its own share.
        assert!(high(820.0) > 180.0 && high(820.0) < 195.0, "{}", high(820.0));
    }

    /// No two places overlap, none leaves the window, and every shown card has one.
    fn check(tree: &Node, window: Area, open: Open, strip: Strip) {
        assert!(tree.valid(), "{tree:?}");
        let (spots, _) = tree.solve(window, open, strip);
        for (i, a) in spots.iter().enumerate() {
            let [l, t, r, b] = a.area;
            assert!(l >= window[0] - 0.01 && t >= window[1] - 0.01 && r <= window[2] + 0.01 && b <= window[3] + 0.01, "outside: {a:?}");
            assert!(r >= l - 0.01 && b >= t - 0.01, "inside out: {a:?}");
            for c in &spots[i + 1..] {
                let over = (r.min(c.area[2]) - l.max(c.area[0])).min(b.min(c.area[3]) - t.max(c.area[1]));
                assert!(over <= 0.01, "{a:?} lies over {c:?}");
            }
        }
        for card in CARDS.into_iter().filter(|&c| open(c) > 0.0) {
            assert_eq!(spots.iter().filter(|s| s.on == card).count(), 1, "{card:?}");
        }
    }

    #[test]
    fn usual_window_keeps_the_usual_sizes() {
        let size = |card| {
            let [l, t, r, b] = at(&Node::standard(), [0.0, 0.0, 1440.0, 820.0], &one_chart, &strips, card);
            [r - l, b - t]
        };
        assert_eq!(size(Card::Tools)[0], 46.0);
        assert!((size(Card::Watch)[0] - 270.0).abs() < 10.0);
        assert!((size(Card::Trade)[1] - 190.0).abs() < 10.0);
        assert_eq!(size(Card::Trade)[0], 1440.0);
    }

    #[test]
    fn the_order_ticket_stands_beside_the_chart() {
        let with = |c: Card| if matches!(c, Card::Chart(1..)) { 0.0 } else { 1.0 };
        for wide in [1280.0, 1600.0, 2560.0] {
            let window = [0.0, 0.0, wide, 820.0];
            let [l, _, r, _] = at(&Node::standard(), window, &with, &strips, Card::Watch);
            assert!(r - l >= 200.0 && (r - wide).abs() < 0.01);
            let [ol, _, or, _] = at(&Node::standard(), window, &with, &strips, Card::Order);
            assert!((or - (l - GAP)).abs() < 0.01 && (or - ol - 276.0).abs() < 0.01);
        }
    }

    #[test]
    fn a_saved_arrangement_changes_places_and_keeps_its_widths() {
        let mut was = Node::standard();
        fn back(n: &mut Node) {
            let Node::Split { kids, .. } = n else { return };
            match kids.iter().position(|k| k.node == only(Card::Order)) {
                Some(at) => {
                    kids.swap(at, at + 1);
                    kids[at].share = 333.0;
                }
                None => kids.iter_mut().for_each(|k| back(&mut k.node)),
            }
        }
        back(&mut was);
        assert!(was != Node::standard());
        let now = was.settled();
        assert!(now.like(&Node::standard()));
        assert!(serde_json::to_string(&now).unwrap().contains("333"));
    }

    #[test]
    fn a_folded_card_is_a_strip_and_the_charts_take_the_rest() {
        let window = [0.0, 0.0, 1440.0, 820.0];
        let folded = |c: Card| match c {
            Card::Tools => Some([18.0, 18.0]),
            Card::Watch => Some([52.0, 52.0]),
            Card::Trade => Some([34.0, 34.0]),
            _ => None,
        };
        let tree = Node::standard();
        let [l, t, r, b] = at(&tree, window, &one_chart, &folded, Card::Chart(0));
        assert_eq!([l, t, r, b], [18.0 + GAP, 0.0, 1440.0 - 52.0 - GAP, 820.0 - 34.0 - GAP]);
        // Nothing left to drag, and unfolding brings the old sizes back.
        assert!(tree.solve(window, &one_chart, &folded).1.is_empty());
        assert_eq!(tree.solve(window, &one_chart, &strips).1.len(), 2);
    }

    #[test]
    fn nothing_ever_overlaps() {
        let windows = [[0.0, 0.0, 1440.0, 820.0], [0.0, 44.0, 900.0, 520.0], [0.0, 0.0, 300.0, 200.0], [0.0, 0.0, 3840.0, 2100.0]];
        // A long made-up session of resizes, hides and folds, the same every run.
        let mut seed = 7u32;
        let mut next = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let mut tree = Node::standard();
        for step in 0..4000 {
            let (_, seams) = tree.solve(windows[next(4)], &all, &strips);
            tree.resize(&seams[next(seams.len())], next(1200) as f32 - 600.0);
            let hidden = [CARDS[next(8)], CARDS[next(8)], CARDS[next(8)]];
            let part = next(100) as f32 / 100.0;
            let open = |c: Card| if c == hidden[0] { 0.0 } else if c == hidden[1] || c == hidden[2] { part } else { 1.0 };
            let away = CARDS[next(8)];
            let folded = |c: Card| if c == away && !matches!(c, Card::Chart(_)) { Some([34.0, 34.0]) } else { strips(c) };
            check(&tree, windows[step % 4], &all, &strips);
            check(&tree, windows[step % 4], &open, &folded);
        }
    }

    /// What version 0.1 saved at first start: tabs beside the watchlist.
    fn old() -> Node {
        fn tabbed(n: &mut Node) {
            match n {
                Node::Cards { cards, on } if cards == &[Card::Watch] => (*cards, *on) = (vec![Card::Watch, Card::News, Card::Indicators], 1),
                Node::Cards { .. } => {}
                Node::Split { kids, .. } => {
                    kids.retain(|k| k.node != only(Card::Order));
                    kids.iter_mut().for_each(|k| tabbed(&mut k.node));
                }
            }
        }
        let mut n = Node::standard();
        tabbed(&mut n);
        n
    }

    #[test]
    fn an_old_arrangement_keeps_its_sizes_but_not_its_places() {
        let window = [0.0, 0.0, 1440.0, 820.0];
        let mut before = old();
        let seams = before.solve(window, &one_chart, &strips).1;
        before.resize(seams.iter().find(|s| s.down).unwrap(), -100.0);
        let high = |n: &Node| at(n, window, &one_chart, &strips, Card::Trade)[1];
        let text = serde_json::to_string(&before).unwrap();
        let after = serde_json::from_str::<Node>(&text).unwrap().settled();
        assert!(after.valid() && after.like(&Node::standard()));
        assert!((high(&after) - high(&before)).abs() < 0.01);
        // The watchlist had been moved to the left: back to the right, at the usual size.
        let moved = split(false, vec![(1.0, only(Card::Watch)), (3.0, old())]);
        assert_eq!(moved.settled(), Node::standard());
        assert_eq!(only(Card::News).settled(), Node::standard());
    }

    #[test]
    fn a_broken_tree_is_refused() {
        assert!(Node::standard().valid());
        assert!(!only(Card::Watch).valid());
        assert!(!split(false, vec![(1.0, Node::standard()), (1.0, only(Card::Watch))]).valid());
    }
}
