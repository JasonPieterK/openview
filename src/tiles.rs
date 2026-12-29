//! The window's cards, kept as a tree of splits. A split shares its room between its
//! children, so no card can ever lie over another, whatever is dragged where.

use crate::state::Side;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Card {
    Chart(u8),
    Watch,
    News,
    Indicators,
    Trade,
    Tools,
}

/// Every card. A tree holds each of them exactly once; hidden ones take no room.
pub const CARDS: [Card; 9] = [Card::Chart(0), Card::Chart(1), Card::Chart(2), Card::Chart(3), Card::Watch, Card::News, Card::Indicators, Card::Trade, Card::Tools];

impl Card {
    /// Whether it may share a place with others, as tabs. Charts and tools never do.
    pub fn tabs(self) -> bool {
        matches!(self, Card::Watch | Card::News | Card::Indicators | Card::Trade)
    }

    /// The smallest it is worth being, wide and tall.
    pub fn min(self) -> [f32; 2] {
        match self {
            Card::Chart(_) => [240.0, 180.0],
            Card::Watch | Card::News | Card::Indicators => [200.0, 90.0],
            Card::Trade => [320.0, 90.0],
            Card::Tools => [40.0, 40.0],
        }
    }
}

/// How thick the drawing tools strip is: standing, then lying flat. Thicker for a finger.
fn tools_thickness() -> [f32; 2] {
    if cfg!(target_os = "android") { [56.0, 52.0] } else { [46.0, 40.0] }
}
/// The share `standard` gives positions and history when it lies along the bottom or top,
/// and the most it takes of a tall screen until the person drags its edge.
const TRADE_FLAT: f32 = 190.0;
const TRADE_HIGH: f32 = 260.0;
/// The room between two cards.
pub const GAP: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    /// One place; with more than one card, `on` is the tab in front.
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

/// Where on a card another one is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Side(Side),
    Middle,
}

/// A place on screen and what is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub area: Area,
    /// The cards there that are shown, and the one in front.
    pub cards: Vec<Card>,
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

fn group(cards: &[Card]) -> Node {
    Node::Cards { cards: cards.to_vec(), on: 0 }
}

fn split(down: bool, kids: Vec<(f32, Node)>) -> Node {
    Node::Split { down, kids: kids.into_iter().map(|(share, node)| Kid { share, node }).collect() }
}

/// `leaf` along one side of `rest`, with these two shares.
fn beside(rest: Node, leaf: Node, side: Side, shares: [f32; 2]) -> Node {
    let down = matches!(side, Side::Top | Side::Bottom);
    let (leaf, rest) = ((shares[0], leaf), (shares[1], rest));
    split(down, if matches!(side, Side::Left | Side::Top) { vec![leaf, rest] } else { vec![rest, leaf] })
}

impl Node {
    /// The first arrangement: four charts in a grid, and the parts on the sides given.
    pub fn standard(tools: Side, watch: Side, trade: Side) -> Node {
        let chart = |i| group(&[Card::Chart(i)]);
        let row = |a, b| split(false, vec![(1.0, chart(a)), (1.0, chart(b))]);
        let mut all = split(true, vec![(1.0, row(0, 1)), (1.0, row(2, 3))]);
        let flat = |s| matches!(s, Side::Top | Side::Bottom);
        // Shares are the pixels of a usual window, so they come out near these sizes.
        all = beside(all, group(&[Card::Watch, Card::News, Card::Indicators]), watch, if flat(watch) { [160.0, 630.0] } else { [270.0, 1120.0] });
        all = beside(all, group(&[Card::Tools]), tools, [1.0, 1.0]);
        beside(all, group(&[Card::Trade]), trade, if flat(trade) { [TRADE_FLAT, 630.0] } else { [400.0, 990.0] })
    }

    fn has(&self, card: Card) -> bool {
        match self {
            Node::Cards { cards, .. } => cards.contains(&card),
            Node::Split { kids, .. } => kids.iter().any(|k| k.node.has(card)),
        }
    }

    fn leaves<'a>(&'a self, out: &mut Vec<&'a [Card]>) {
        match self {
            Node::Cards { cards, .. } => out.push(cards),
            Node::Split { kids, .. } => kids.iter().for_each(|k| k.node.leaves(out)),
        }
    }

    /// The other cards in `card`'s place.
    pub fn group_of(&self, card: Card) -> Vec<Card> {
        let mut all = Vec::new();
        self.leaves(&mut all);
        all.into_iter().find(|g| g.contains(&card)).map_or_else(Vec::new, <[Card]>::to_vec)
    }

    /// Whether a saved tree can be used: every card once, and nothing broken.
    pub fn valid(&self) -> bool {
        fn sound(n: &Node, depth: usize) -> bool {
            depth < 24
                && match n {
                    Node::Cards { cards, on } => *on < cards.len() && (cards.len() == 1 || cards.iter().all(|c| c.tabs())),
                    Node::Split { kids, .. } => kids.len() > 1 && kids.iter().all(|k| k.share.is_finite() && k.share > 0.0 && sound(&k.node, depth + 1)),
                }
        }
        let mut all = Vec::new();
        self.leaves(&mut all);
        let cards: Vec<Card> = all.into_iter().flatten().copied().collect();
        sound(self, 0) && cards.len() == CARDS.len() && CARDS.iter().all(|c| cards.contains(c))
    }

    /// Bring a tab to the front.
    pub fn front(&mut self, card: Card) {
        match self {
            Node::Cards { cards, on } => {
                if let Some(at) = cards.iter().position(|&c| c == card) {
                    *on = at;
                }
            }
            Node::Split { kids, .. } => kids.iter_mut().for_each(|k| k.node.front(card)),
        }
    }

    /// Take a card out; a place left empty closes up. False when nothing is left.
    fn remove(&mut self, card: Card) -> bool {
        match self {
            Node::Cards { cards, on } => {
                if let Some(at) = cards.iter().position(|&c| c == card) {
                    cards.remove(at);
                    // The tab before comes to the front, never the one after.
                    if *on >= at {
                        *on = on.saturating_sub(1);
                    }
                }
                !cards.is_empty()
            }
            Node::Split { kids, .. } => {
                kids.retain_mut(|k| k.node.remove(card));
                self.tidy();
                !matches!(self, Node::Split { kids, .. } if kids.is_empty())
            }
        }
    }

    /// A split with one child is that child; a split inside one going the same way joins it.
    fn tidy(&mut self) {
        let Node::Split { down, kids } = self else { return };
        let down = *down;
        let mut flat = Vec::with_capacity(kids.len());
        for kid in kids.drain(..) {
            match kid.node {
                Node::Split { down: d, kids: inner } if d == down => {
                    let all: f32 = inner.iter().map(|k| k.share).sum();
                    flat.extend(inner.into_iter().map(|k| Kid { share: kid.share * k.share / all, node: k.node }));
                }
                node => flat.push(Kid { share: kid.share, node }),
            }
        }
        *kids = flat;
        if kids.len() == 1 {
            let only = kids.remove(0).node;
            *self = only;
        }
    }

    /// Put `leaf` on one side of the place that holds `target`, taking half of it.
    fn insert(&mut self, target: Card, leaf: Node, side: Side) {
        let want = matches!(side, Side::Top | Side::Bottom);
        let after = matches!(side, Side::Right | Side::Bottom);
        match self {
            Node::Cards { .. } => {
                let here = std::mem::replace(self, group(&[]));
                *self = beside(here, leaf, side, [1.0, 1.0]);
            }
            Node::Split { down, kids } => {
                let Some(at) = kids.iter().position(|k| k.node.has(target)) else { return };
                if *down == want && matches!(kids[at].node, Node::Cards { .. }) {
                    kids[at].share /= 2.0;
                    let share = kids[at].share;
                    kids.insert(at + usize::from(after), Kid { share, node: leaf });
                } else {
                    kids[at].node.insert(target, leaf, side);
                }
            }
        }
    }

    fn place(&self, card: Card) -> Option<(Vec<Card>, usize)> {
        match self {
            Node::Cards { cards, on } => cards.contains(&card).then(|| (cards.clone(), *on)),
            Node::Split { kids, .. } => kids.iter().find_map(|k| k.node.place(card)),
        }
    }

    /// Two places trade what is in them.
    fn trade(&mut self, a: &(Vec<Card>, usize), b: &(Vec<Card>, usize)) {
        match self {
            Node::Cards { cards, on } => {
                if *cards == a.0 {
                    (*cards, *on) = b.clone();
                } else if *cards == b.0 {
                    (*cards, *on) = a.clone();
                }
            }
            Node::Split { kids, .. } => kids.iter_mut().for_each(|k| k.node.trade(a, b)),
        }
    }

    /// Let `card` go on the place that holds `target`. True if anything moved.
    pub fn drop_on(&mut self, card: Card, target: Card, at: At) -> bool {
        let before = self.clone();
        let there = self.group_of(target);
        // Onto its own place: aim at a neighbouring tab, if it has one to leave behind.
        let target = match there.contains(&card) {
            true => match there.into_iter().find(|&c| c != card) {
                Some(other) => other,
                None => return false,
            },
            false => target,
        };
        match at {
            At::Side(side) => {
                self.remove(card);
                self.insert(target, group(&[card]), side);
            }
            At::Middle if card.tabs() && target.tabs() => {
                if self.group_of(target).contains(&card) {
                    return false;
                }
                self.remove(card);
                self.join(card, target);
            }
            // A chart or the tools cannot be a tab: the two places trade what they hold.
            At::Middle => {
                if let (Some(a), Some(b)) = (self.place(card), self.place(target)) {
                    if a.0 != b.0 {
                        self.trade(&a, &b);
                    }
                }
            }
        }
        self.tidy();
        *self != before
    }

    fn join(&mut self, card: Card, target: Card) {
        match self {
            Node::Cards { cards, on } => {
                if cards.contains(&target) {
                    cards.push(card);
                    *on = cards.len() - 1;
                }
            }
            Node::Split { kids, .. } => kids.iter_mut().for_each(|k| k.node.join(card, target)),
        }
    }

    /// Let `card` go on an edge of the window: it takes that whole side.
    pub fn drop_edge(&mut self, card: Card, side: Side) -> bool {
        let before = self.clone();
        self.remove(card);
        let want = matches!(side, Side::Top | Side::Bottom);
        let after = matches!(side, Side::Right | Side::Bottom);
        match self {
            Node::Split { down, kids } if *down == want => {
                let share = kids.iter().map(|k| k.share).sum::<f32>() / 3.0;
                kids.insert(if after { kids.len() } else { 0 }, Kid { share, node: group(&[card]) });
            }
            _ => {
                let rest = std::mem::replace(self, group(&[]));
                *self = beside(rest, group(&[card]), side, [1.0, 3.0]);
            }
        }
        *self != before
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

    /// Lay the cards into `area`. `open` says how far each card is shown: 0 hidden,
    /// 1 fully, and in between while it slides in or out.
    pub fn solve(&self, area: Area, open: &dyn Fn(Card) -> f32) -> (Vec<Spot>, Vec<Seam>) {
        let (mut spots, mut seams) = (Vec::new(), Vec::new());
        self.lay(area, open, &mut Vec::new(), &mut spots, &mut seams);
        (spots, seams)
    }

    fn open(&self, open: &dyn Fn(Card) -> f32) -> f32 {
        match self {
            Node::Cards { cards, .. } => cards.iter().fold(0.0_f32, |m, &c| m.max(open(c))),
            Node::Split { kids, .. } => kids.iter().fold(0.0_f32, |m, k| m.max(k.node.open(open))),
        }
        .clamp(0.0, 1.0)
    }

    /// Its set thickness along one way, when all it shows is the tools strip.
    fn fixed(&self, down: bool, open: &dyn Fn(Card) -> f32) -> Option<f32> {
        match self {
            Node::Cards { cards, .. } => (cards.as_slice() == [Card::Tools]).then(|| tools_thickness()[usize::from(down)]),
            Node::Split { kids, .. } => {
                let mut shown = kids.iter().filter(|k| k.node.open(open) > 0.0);
                let only = shown.next()?;
                shown.next().is_none().then(|| only.node.fixed(down, open))?
            }
        }
    }

    /// The least room along one way.
    fn least(&self, down: bool, open: &dyn Fn(Card) -> f32) -> f32 {
        match self {
            Node::Cards { cards, .. } => cards.iter().filter(|&&c| open(c) > 0.0).fold(0.0, |m, &c| m.max(c.min()[usize::from(down)] * open(c).min(1.0))),
            Node::Split { down: d, kids } => {
                let each = kids.iter().map(|k| k.node.least(down, open));
                if *d == down { each.sum() } else { each.fold(0.0, f32::max) }
            }
        }
    }

    fn lay(&self, area: Area, open: &dyn Fn(Card) -> f32, path: &mut Vec<usize>, spots: &mut Vec<Spot>, seams: &mut Vec<Seam>) {
        match self {
            Node::Cards { cards, on } => {
                let shown: Vec<Card> = cards.iter().copied().filter(|&c| open(c) > 0.0).collect();
                let front = cards.get(*on).copied().filter(|c| shown.contains(c)).or_else(|| shown.first().copied());
                if let Some(on) = front {
                    spots.push(Spot { area, cards: shown, on });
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
                let fixed: Vec<Option<f32>> = shown.iter().map(|k| k.1.node.fixed(down, open).map(|t| t * k.2)).collect();
                let least: Vec<f32> = shown.iter().map(|k| k.1.node.least(down, open)).collect();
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
                    kid.node.lay(part, open, path, spots, seams);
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
    #[test]
    fn a_tall_screen_keeps_positions_low() {
        use super::*;
        let tree = Node::standard(Side::Left, Side::Right, Side::Bottom);
        let high = |screen: f32| {
            let (spots, _) = tree.solve([0.0, 0.0, 1080.0, screen], &|c| if matches!(c, Card::Chart(1..)) { 0.0 } else { 1.0 });
            let a = spots.iter().find(|s| s.on == Card::Trade).unwrap().area;
            a[3] - a[1]
        };
        assert!(high(1840.0) <= 260.5, "{}", high(1840.0));
        // A usual window keeps its own share.
        assert!(high(820.0) > 180.0 && high(820.0) < 195.0, "{}", high(820.0));
    }

    use super::*;

    fn all(_: Card) -> f32 {
        1.0
    }

    fn start() -> Node {
        Node::standard(Side::Left, Side::Right, Side::Bottom)
    }

    /// No two places overlap, none leaves the window, and every shown card has one.
    fn check(tree: &Node, window: Area, open: &dyn Fn(Card) -> f32) {
        assert!(tree.valid(), "{tree:?}");
        let (spots, _) = tree.solve(window, open);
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
            assert_eq!(spots.iter().filter(|s| s.cards.contains(&card)).count(), 1, "{card:?}");
        }
    }

    #[test]
    fn usual_window_keeps_the_usual_sizes() {
        let (spots, _) = start().solve([0.0, 0.0, 1440.0, 820.0], &|c| if matches!(c, Card::Chart(1..)) { 0.0 } else { 1.0 });
        let size = |card| {
            let [l, t, r, b] = spots.iter().find(|s| s.cards.contains(&card)).unwrap().area;
            [r - l, b - t]
        };
        assert_eq!(size(Card::Tools)[0], 46.0);
        assert!((size(Card::Watch)[0] - 270.0).abs() < 10.0);
        assert!((size(Card::Trade)[1] - 190.0).abs() < 10.0);
        assert_eq!(size(Card::Trade)[0], 1440.0);
    }

    #[test]
    fn nothing_ever_overlaps() {
        let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom];
        let windows = [[0.0, 0.0, 1440.0, 820.0], [0.0, 44.0, 900.0, 520.0], [0.0, 0.0, 300.0, 200.0], [0.0, 0.0, 3840.0, 2100.0]];
        // A long made-up session of drags, hides and resizes, the same every run.
        let mut seed = 7u32;
        let mut next = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let mut tree = start();
        for step in 0..4000 {
            let card = CARDS[next(CARDS.len())];
            match next(8) {
                0 => _ = tree.drop_edge(card, sides[next(4)]),
                1 | 2 => _ = tree.drop_on(card, CARDS[next(CARDS.len())], At::Middle),
                3 => {
                    let (_, seams) = tree.solve(windows[next(4)], &all);
                    if !seams.is_empty() {
                        tree.resize(&seams[next(seams.len())], next(1200) as f32 - 600.0);
                    }
                }
                _ => _ = tree.drop_on(card, CARDS[next(CARDS.len())], At::Side(sides[next(4)])),
            }
            let hidden = [CARDS[next(9)], CARDS[next(9)], CARDS[next(9)]];
            let part = next(100) as f32 / 100.0;
            let open = |c: Card| if c == hidden[0] { 0.0 } else if c == hidden[1] || c == hidden[2] { part } else { 1.0 };
            check(&tree, windows[step % 4], &all);
            check(&tree, windows[step % 4], &open);
        }
    }

    #[test]
    fn drops_do_what_they_say() {
        let window = [0.0, 0.0, 1440.0, 820.0];
        let mut tree = start();
        let at = |tree: &Node, card| tree.solve(window, &all).0.into_iter().find(|s| s.cards.contains(&card)).unwrap().area;
        // News leaves the watchlist's tabs and sits under it.
        assert!(tree.drop_on(Card::News, Card::Watch, At::Side(Side::Bottom)));
        assert!(at(&tree, Card::News)[1] > at(&tree, Card::Watch)[1]);
        assert_eq!(at(&tree, Card::News)[0], at(&tree, Card::Watch)[0]);
        // Back in the middle: tabs again, with the one just dropped in front.
        assert!(tree.drop_on(Card::News, Card::Watch, At::Middle));
        assert_eq!(tree.solve(window, &all).0.iter().find(|s| s.cards.contains(&Card::News)).unwrap().on, Card::News);
        // A chart dropped on a chart swaps with it.
        let was = [at(&tree, Card::Chart(0)), at(&tree, Card::Chart(1))];
        assert!(tree.drop_on(Card::Chart(0), Card::Chart(1), At::Middle));
        assert_eq!([at(&tree, Card::Chart(1)), at(&tree, Card::Chart(0))], was);
        // An edge of the window gives the whole side.
        assert!(tree.drop_edge(Card::Watch, Side::Left));
        assert_eq!([at(&tree, Card::Watch)[0], at(&tree, Card::Watch)[1], at(&tree, Card::Watch)[3]], [0.0, 0.0, 820.0]);
        // Onto its own place with nothing else there: nothing happens.
        assert!(!tree.drop_on(Card::Trade, Card::Trade, At::Side(Side::Left)));
    }

    #[test]
    fn a_saved_tree_comes_back_and_a_broken_one_is_refused() {
        let tree = start();
        let back: Node = serde_json::from_str(&serde_json::to_string(&tree).unwrap()).unwrap();
        assert_eq!(back, tree);
        assert!(!group(&[Card::Watch]).valid());
        assert!(!split(false, vec![(1.0, tree.clone()), (1.0, group(&[Card::Watch]))]).valid());
    }
}
