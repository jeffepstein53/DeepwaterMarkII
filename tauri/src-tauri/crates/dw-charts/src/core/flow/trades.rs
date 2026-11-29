//! Executed trades shared by the footprint and Big Trades (port of charts/core/Trades.h/.cpp).
//!   Side / SideClassifier  who was the aggressor (exact from the feed, else quote rule, else tick rule)
//!   Trade                  one aggregated trade, price in ticks
//!   TradeTape              the trades of one market in id order, fixed capacity, with the id ranges still missing

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Sell = -1,
    #[default]
    Unknown = 0,
    Buy = 1,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideFrom {
    #[default]
    Exact,
    Quote,
    TickRule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trade {
    pub id: i64,
    pub time_ms: i64,
    pub ticks: i64,
    pub qty: f64,
    pub side: Side,
    pub from: SideFrom,
}

/// The best bid/ask at the time of a trade, in ticks (ask <= bid is refused).
#[derive(Clone, Copy, Debug, Default)]
pub struct Quote {
    pub bid: i64,
    pub ask: i64,
}

/// The aggressor side of each trade, in arrival order: exact, else the quote rule (Lee–Ready), else the tick rule.
#[derive(Clone, Debug, Default)]
pub struct SideClassifier {
    have: bool,
    last_ticks: i64,
    last_side: Side,
    last_from: SideFrom,
    approximate: bool,
}

impl SideClassifier {
    pub fn classify(&mut self, ticks: i64, exact: Side, quote: Option<&Quote>) -> Side {
        let mut s = Side::Unknown;
        if exact != Side::Unknown {
            s = exact;
            self.last_from = SideFrom::Exact;
        } else {
            if let Some(q) = quote.filter(|q| q.ask > q.bid) {
                self.last_from = SideFrom::Quote;
                if ticks >= q.ask {
                    s = Side::Buy;
                } else if ticks <= q.bid {
                    s = Side::Sell;
                } else {
                    let (twice, sum) = (2 * ticks, q.bid + q.ask);
                    if twice > sum {
                        s = Side::Buy;
                    } else if twice < sum {
                        s = Side::Sell;
                    }
                }
            }
            if s == Side::Unknown {
                self.last_from = SideFrom::TickRule;
                if self.have {
                    s = if ticks > self.last_ticks {
                        Side::Buy
                    } else if ticks < self.last_ticks {
                        Side::Sell
                    } else {
                        self.last_side
                    };
                }
            }
            self.approximate = true;
        }
        self.have = true;
        self.last_ticks = ticks;
        self.last_side = s;
        s
    }
    pub fn last_from(&self) -> SideFrom {
        self.last_from
    }
    pub fn approximate(&self) -> bool {
        self.approximate
    }
    pub fn reset(&mut self) {
        *self = SideClassifier::default();
    }
}

/// Missing ids, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    pub from: i64,
    pub to: i64,
}

/// The trades of one market ordered by id, at most capacity() of them (a ring allocated once).
#[derive(Clone, Debug)]
pub struct TradeTape {
    buf: Vec<Trade>,
    head: usize,
    size: usize,
    gaps: Vec<Gap>,
    generation: u64,
    dropped: u64,
}

impl TradeTape {
    pub fn new(capacity: usize) -> TradeTape {
        TradeTape { buf: vec![Trade::default(); capacity.max(1)], head: 0, size: 0, gaps: Vec::with_capacity(64), generation: 0, dropped: 0 }
    }
    pub fn len(&self) -> usize {
        self.size
    }
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
    pub fn full(&self) -> bool {
        self.size == self.buf.len()
    }
    /// 0 = oldest
    pub fn get(&self, i: usize) -> &Trade {
        &self.buf[(self.head + i) % self.buf.len()]
    }
    fn at(&mut self, i: usize) -> &mut Trade {
        let n = self.buf.len();
        &mut self.buf[(self.head + i) % n]
    }
    pub fn front(&self) -> &Trade {
        self.get(0)
    }
    pub fn back(&self) -> &Trade {
        self.get(self.size - 1)
    }
    pub fn first_id(&self) -> i64 {
        if self.size > 0 {
            self.front().id
        } else {
            -1
        }
    }
    pub fn last_id(&self) -> i64 {
        if self.size > 0 {
            self.back().id
        } else {
            -1
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Trade> + '_ {
        (0..self.size).map(move |i| self.get(i))
    }
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }
    pub fn missing(&self) -> i64 {
        self.gaps.iter().map(|g| g.to - g.from + 1).sum()
    }
    /// Accept the gap starting at `from` as a permanent hole.
    pub fn forget_gap(&mut self, from: i64) -> bool {
        if let Some(k) = self.gaps.iter().position(|g| g.from == from) {
            self.gaps.remove(k);
            return true;
        }
        false
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
    /// First index with trade id >= id (len() if none).
    pub fn lower_bound(&self, id: i64) -> usize {
        let (mut lo, mut hi) = (0, self.size);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.get(mid).id < id {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
    /// First index with time >= ms (times never decrease along ids).
    pub fn lower_bound_time(&self, ms: i64) -> usize {
        let (mut lo, mut hi) = (0, self.size);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.get(mid).time_ms < ms {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn drop_front(&mut self) {
        self.head = (self.head + 1) % self.buf.len();
        self.size -= 1;
        self.dropped += 1;
        self.generation += 1;
        let first = self.first_id();
        let mut k = 0;
        while k < self.gaps.len() && (self.size == 0 || self.gaps[k].to < first) {
            k += 1;
        }
        if k > 0 {
            self.gaps.drain(..k);
        }
    }
    fn add_gap(&mut self, from: i64, to: i64) {
        if from > to {
            return;
        }
        let at = self.gaps.partition_point(|g| g.from < from);
        self.gaps.insert(at, Gap { from, to });
    }
    /// Index of the gap holding id, if any.
    fn gap_of(&self, id: i64) -> Option<usize> {
        let k = self.gaps.partition_point(|g| g.from <= id);
        if k == 0 || id > self.gaps[k - 1].to {
            None
        } else {
            Some(k - 1)
        }
    }
    fn remove_id(&mut self, id: i64) {
        let Some(k) = self.gap_of(id) else { return };
        let g = self.gaps[k];
        if g.from == g.to {
            self.gaps.remove(k);
        } else if id == g.from {
            self.gaps[k].from += 1;
        } else if id == g.to {
            self.gaps[k].to -= 1;
        } else {
            self.gaps[k].to = id - 1;
            self.gaps.insert(k + 1, Gap { from: id + 1, to: g.to });
        }
    }

    /// Live trades. An id jump leaves a gap; an id at or below the last is ignored. When full, the oldest is dropped.
    pub fn append(&mut self, t: &Trade) -> bool {
        if self.size > 0 && t.id <= self.last_id() {
            return false;
        }
        if self.full() {
            self.drop_front();
        }
        if self.size > 0 && t.id > self.last_id() + 1 {
            self.add_gap(self.last_id() + 1, t.id - 1);
        }
        let n = self.buf.len();
        self.buf[(self.head + self.size) % n] = *t;
        self.size += 1;
        true
    }

    /// Takes trades ascending by id; returns how many were stored. max_older: at most this many trades older than the
    /// first one are kept (the history budget), the newest of them first.
    pub fn merge(&mut self, t: &[Trade], max_older: usize) -> usize {
        let n = t.len();
        if n == 0 {
            return 0;
        }
        if self.size == 0 {
            let take = n.min(self.buf.len()).min(max_older);
            let mut stored = 0;
            for x in &t[n - take..] {
                if self.append(x) {
                    stored += 1;
                }
            }
            return stored;
        }
        let mut stored = 0;
        // 1. older than the first trade: from the newest of them backwards, while there is room and budget
        let first0 = self.first_id();
        let mut older = 0;
        while older < n && t[older].id < first0 {
            older += 1;
        }
        if older > 0 {
            let keep = older.min(self.buf.len() - self.size).min(max_older);
            if keep > 0 {
                let mut next = first0;
                let mut k = older;
                while k > older - keep {
                    k -= 1;
                    if t[k].id >= next {
                        continue;
                    }
                    if t[k].id < next - 1 {
                        self.add_gap(t[k].id + 1, next - 1);
                    }
                    self.head = (self.head + self.buf.len() - 1) % self.buf.len();
                    self.buf[self.head] = t[k];
                    self.size += 1;
                    stored += 1;
                    next = t[k].id;
                }
                if stored > 0 {
                    self.generation += 1;
                }
            }
        }
        // 2. inside the tape: only ids of a gap, inserted by runs that go to the same place
        let mut k = older;
        let last0 = self.last_id();
        let mut inserted = false;
        while k < n && t[k].id <= last0 {
            let id = t[k].id;
            if self.gap_of(id).is_none() {
                k += 1;
                continue;
            }
            let mut pos = self.lower_bound(id);
            let mut run_end = k + 1;
            while run_end < n && t[run_end].id <= last0 && t[run_end].id > t[run_end - 1].id && self.lower_bound(t[run_end].id) == pos {
                if self.gap_of(t[run_end].id).is_none() {
                    break;
                }
                run_end += 1;
            }
            if run_end - k > self.buf.len() {
                k = run_end - self.buf.len();
            }
            let m = run_end - k;
            while self.size + m > self.buf.len() && self.size > 0 {
                self.drop_front();
            }
            if self.first_id() > t[k].id {
                k = run_end;
                continue;
            }
            pos = self.lower_bound(id);
            let mut j = self.size;
            while j > pos {
                j -= 1;
                let v = *self.get(j);
                *self.at(j + m) = v;
            }
            for j in 0..m {
                *self.at(pos + j) = t[k + j];
                self.remove_id(t[k + j].id);
            }
            self.size += m;
            stored += m;
            inserted = true;
            k = run_end;
        }
        if inserted {
            self.generation += 1;
        }
        // 3. newer than the last trade
        for x in &t[k..] {
            if self.append(x) {
                stored += 1;
            }
        }
        stored
    }
}
