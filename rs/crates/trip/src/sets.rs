//! The cheapest store sets for a shopping list (`cheapestSets` in `src/lib/trip.ts`): which stores, up to a number of
//! stops, make the list cheapest, best first. Every store in a set supplies something.

use std::cmp::Ordering;
use std::collections::HashMap;

/// The cheapest offer for one list line at one store. `key` points back at the caller's own row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Offer {
    pub store_id: u32,
    pub price: f64,
    pub key: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoreSet {
    pub store_ids: Vec<u32>,
    pub cost: f64,
    /// List lines nobody in the set sells.
    pub missing: Vec<usize>,
    /// The cheapest offer for each list line within the set.
    pub picks: Vec<Option<Offer>>,
}

/// Fewest missing lines, then cheapest, then fewest stores (`better` in the TypeScript, which subtracts).
fn better(x: &StoreSet, y: &StoreSet) -> Ordering {
    x.missing.len().cmp(&y.missing.len()).then(x.cost.partial_cmp(&y.cost).unwrap_or(Ordering::Equal)).then(x.store_ids.len().cmp(&y.store_ids.len()))
}

struct Walk<'a> {
    ids: Vec<u32>,
    best: Vec<HashMap<u32, &'a Offer>>,
    max_stops: usize,
    keep: usize,
    top: Vec<StoreSet>,
}

impl Walk<'_> {
    fn consider(&mut self, set: &[u32], picks: &[Option<Offer>]) {
        // Skip sets with a store that supplies nothing.
        if set.iter().any(|id| !picks.iter().any(|p| p.is_some_and(|p| p.store_id == *id))) {
            return;
        }
        let missing: Vec<usize> = picks.iter().enumerate().filter(|(_, p)| p.is_none()).map(|(i, _)| i).collect();
        let cost = picks.iter().fold(0.0, |sum, p| sum + p.map_or(0.0, |p| p.price));
        let cand = StoreSet { store_ids: set.to_vec(), cost, missing, picks: picks.to_vec() };
        if self.top.len() >= self.keep && better(&cand, &self.top[self.top.len() - 1]) != Ordering::Less {
            return;
        }
        let mut i = self.top.len();
        while i > 0 && better(&cand, &self.top[i - 1]) == Ordering::Less {
            i -= 1;
        }
        self.top.insert(i, cand);
        if self.top.len() > self.keep {
            self.top.pop();
        }
    }

    fn walk(&mut self, start: usize, set: &mut Vec<u32>, picks: &[Option<Offer>]) {
        if !set.is_empty() {
            self.consider(set, picks);
        }
        if set.len() == self.max_stops {
            return;
        }
        for i in start..self.ids.len() {
            let id = self.ids[i];
            let next: Vec<Option<Offer>> = picks
                .iter()
                .enumerate()
                .map(|(line, p)| match self.best[line].get(&id) {
                    Some(o) if p.is_none_or(|p| o.price < p.price) => Some(**o),
                    _ => *p,
                })
                .collect();
            set.push(id);
            self.walk(i + 1, set, &next);
            set.pop();
        }
    }
}

/// Cheapest store sets of up to `max_stops` stores, best first. `offers_by_line` holds, for each list line, the
/// cheapest offer at each store that has it. Candidates are the cheapest `per_line` stores of each line, and only the
/// best `keep` sets are kept as the walk goes.
pub fn cheapest_sets(offers_by_line: &[Vec<Offer>], max_stops: usize, keep: usize, per_line: usize) -> Vec<StoreSet> {
    let mut ids: Vec<u32> = Vec::new();
    for offers in offers_by_line {
        let mut sorted: Vec<&Offer> = offers.iter().collect();
        sorted.sort_by(|a, b| a.price.partial_cmp(&b.price).unwrap_or(Ordering::Equal));
        for o in sorted.into_iter().take(per_line) {
            if !ids.contains(&o.store_id) {
                ids.push(o.store_id);
            }
        }
    }
    let best = offers_by_line.iter().map(|offers| offers.iter().map(|o| (o.store_id, o)).collect()).collect();
    let mut w = Walk { ids, best, max_stops, keep, top: Vec::new() };
    let none = vec![None; offers_by_line.len()];
    w.walk(0, &mut Vec::new(), &none);
    w.top
}

/// `cheapestSets`'s defaults: the best 8 sets from each line's 12 cheapest stores.
pub fn cheapest(offers_by_line: &[Vec<Offer>], max_stops: usize) -> Vec<StoreSet> {
    cheapest_sets(offers_by_line, max_stops, 8, 12)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(store_id: u32, price: f64) -> Offer {
        Offer { store_id, price, key: 0 }
    }

    #[test]
    fn two_stores_beat_one() {
        // Store 1 is cheap for line 0, store 2 for line 1, store 3 has both at a middling price.
        let lines = vec![vec![o(1, 10.0), o(3, 15.0)], vec![o(2, 20.0), o(3, 22.0)]];
        let one = cheapest(&lines, 1);
        assert_eq!(one[0].store_ids, vec![3]);
        assert_eq!(one[0].cost, 37.0);
        let two = cheapest(&lines, 2);
        assert_eq!(two[0].store_ids, vec![1, 2]);
        assert_eq!(two[0].cost, 30.0);
        // A set with a store that supplies nothing is never offered.
        assert!(two.iter().all(|s| !(s.store_ids.contains(&3) && s.store_ids.contains(&1) && s.store_ids.contains(&2))));
    }

    #[test]
    fn missing_lines_rank_last() {
        let lines = vec![vec![o(1, 5.0)], vec![o(2, 50.0)]];
        let sets = cheapest(&lines, 1);
        assert_eq!(sets.iter().map(|s| s.missing.len()).collect::<Vec<_>>(), vec![1, 1]);
        assert_eq!(sets[0].store_ids, vec![1]);
    }
}
