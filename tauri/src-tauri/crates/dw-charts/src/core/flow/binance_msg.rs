//! Binance aggTrade messages (WebSocket and REST pages), read without allocation and refused rather than guessed
//! (port of the aggTrade half of charts/core/BinanceMsg.cpp).
use super::ticks::{parse_decimal_prefix, Decimal};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AggTrade {
    /// a: aggregate trade id (consecutive on one market)
    pub id: i64,
    pub first_id: i64,
    pub last_id: i64,
    /// T: trade time
    pub time_ms: i64,
    /// E: event time (WS only; 0 for REST)
    pub event_ms: i64,
    pub price: Decimal,
    pub qty: Decimal,
    /// m
    pub buyer_maker: bool,
}

struct R<'a> {
    s: &'a [u8],
    p: usize,
}
impl<'a> R<'a> {
    fn ws(&mut self) {
        while self.p < self.s.len() && matches!(self.s[self.p], b' ' | b'\n' | b'\r' | b'\t') {
            self.p += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.p).copied()
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        if self.peek()? != b'"' {
            return None;
        }
        self.p += 1;
        let b = self.p;
        while self.p < self.s.len() && self.s[self.p] != b'"' {
            if self.s[self.p] == b'\\' {
                return None;
            }
            self.p += 1;
        }
        if self.p >= self.s.len() {
            return None;
        }
        let out = &self.s[b..self.p];
        self.p += 1;
        Some(out)
    }
    fn int(&mut self) -> Option<i64> {
        let (d, n) = parse_decimal_prefix(&self.s[self.p..]);
        self.p += n;
        (d.ok && d.exp == 0).then_some(d.mant)
    }
    fn skip_value(&mut self) -> bool {
        match self.peek() {
            None => false,
            Some(b'"') => self.string().is_some(),
            Some(b'{') | Some(b'[') => false,
            _ => {
                while self.p < self.s.len() && self.s[self.p] != b',' && self.s[self.p] != b'}' {
                    self.p += 1;
                }
                true
            }
        }
    }
    fn object(&mut self) -> Option<AggTrade> {
        let mut out = AggTrade { id: -1, first_id: -1, last_id: -1, ..Default::default() };
        self.ws();
        if self.peek()? != b'{' {
            return None;
        }
        self.p += 1;
        let (mut ha, mut hp, mut hq, mut ht, mut hm) = (false, false, false, false, false);
        self.ws();
        if self.peek() == Some(b'}') {
            return None;
        }
        while self.p < self.s.len() {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.peek()? != b':' {
                return None;
            }
            self.p += 1;
            self.ws();
            match key {
                b"e" => {
                    if self.string()? != b"aggTrade" {
                        return None;
                    }
                }
                b"a" => {
                    out.id = self.int()?;
                    ha = true;
                }
                b"p" | b"q" => {
                    let v = self.string()?;
                    let (d, n) = parse_decimal_prefix(v);
                    if !d.ok || n != v.len() {
                        return None;
                    }
                    if key == b"p" {
                        out.price = d;
                        hp = true;
                    } else {
                        out.qty = d;
                        hq = true;
                    }
                }
                b"f" => out.first_id = self.int()?,
                b"l" => out.last_id = self.int()?,
                b"T" => {
                    out.time_ms = self.int()?;
                    ht = true;
                }
                b"E" => out.event_ms = self.int()?,
                b"m" => {
                    let rest = &self.s[self.p..];
                    if rest.starts_with(b"true") {
                        out.buyer_maker = true;
                        self.p += 4;
                    } else if rest.starts_with(b"false") {
                        out.buyer_maker = false;
                        self.p += 5;
                    } else {
                        return None;
                    }
                    hm = true;
                }
                _ => {
                    if !self.skip_value() {
                        return None;
                    }
                }
            }
            self.ws();
            match self.peek()? {
                b',' => {
                    self.p += 1;
                    continue;
                }
                b'}' => {
                    self.p += 1;
                    return (ha && hp && hq && ht && hm).then_some(out);
                }
                _ => return None,
            }
        }
        None
    }
}

/// One aggTrade object, nothing after it but spaces.
pub fn parse_agg_trade(text: &[u8]) -> Option<AggTrade> {
    let mut r = R { s: text, p: 0 };
    let t = r.object()?;
    r.ws();
    (r.p == text.len()).then_some(t)
}

/// A REST page `[{...},...]`. What was read before a bad element stays in `out`.
pub fn parse_agg_trades_page(body: &[u8], out: &mut Vec<AggTrade>) -> bool {
    let mut r = R { s: body, p: 0 };
    r.ws();
    if r.peek() != Some(b'[') {
        return false;
    }
    r.p += 1;
    r.ws();
    if r.peek() == Some(b']') {
        r.p += 1;
        r.ws();
        return r.p == body.len();
    }
    while r.p < body.len() {
        let Some(t) = r.object() else { return false };
        out.push(t);
        r.ws();
        match r.peek() {
            Some(b',') => r.p += 1,
            Some(b']') => {
                r.p += 1;
                r.ws();
                return r.p == body.len();
            }
            _ => return false,
        }
    }
    false
}
