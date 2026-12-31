//! What people type: coordinates, numbers, colours.
use shaku_core::*;

/// Full-width characters, which Japanese input methods produce, become ASCII.
pub fn normalize(s: &str) -> String {
    // In ドーナツ it is part of the word, before a number it is meant as a minus.
    let kana = |c: char| ('ぁ'..='ヿ').contains(&c);
    let mut before = ' ';
    s.chars()
        .map(|c| (std::mem::replace(&mut before, c), c))
        .map(|(before, c)| match c {
            'ー' if kana(before) => c,
            '\u{3000}' => ' ',
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '、' => ',',
            '。' => '.',
            'ー' | '−' => '-',
            '×' => '*',
            '÷' => '/',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// A number or a calculation: `1/2`, `3*910+45`, `sqrt(2)*50`. Angles of sin,
/// cos and tan are in degrees.
pub fn number(s: &str) -> Option<f64> {
    let mut c = Calc { s: s.as_bytes(), at: 0, depth: 0 };
    let v = c.sum()?;
    c.blanks();
    (c.at == c.s.len() && v.is_finite()).then_some(v)
}

struct Calc<'a> {
    s: &'a [u8],
    at: usize,
    depth: u32,
}

impl Calc<'_> {
    fn blanks(&mut self) {
        while self.s.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.blanks();
        let hit = self.s.get(self.at) == Some(&c);
        self.at += hit as usize;
        hit
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.eat(b'+') {
                v += self.product()?;
            } else if self.eat(b'-') {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.signed()?;
        loop {
            if self.eat(b'*') {
                v *= self.signed()?;
            } else if self.eat(b'/') {
                v /= self.signed()?;
            } else if self.eat(b'%') {
                v = v.rem_euclid(self.signed()?);
            } else {
                return Some(v);
            }
        }
    }
    /// The sign comes after the power: -2^2 is -4.
    fn signed(&mut self) -> Option<f64> {
        // Text pasted by accident must not exhaust the stack.
        self.depth += 1;
        if self.depth > 100 {
            return None;
        }
        let v = if self.eat(b'-') {
            -self.signed()?
        } else if self.eat(b'+') {
            self.signed()?
        } else {
            let v = self.value()?;
            if self.eat(b'^') { v.powf(self.signed()?) } else { v }
        };
        self.depth -= 1;
        Some(v)
    }
    fn value(&mut self) -> Option<f64> {
        if self.eat(b'(') {
            let v = self.sum()?;
            return self.eat(b')').then_some(v);
        }
        let from = self.at;
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_alphabetic() || self.at > from && self.s[from..].starts_with(b"atan2") && *c == b'2') {
            self.at += 1;
        }
        let name = std::str::from_utf8(&self.s[from..self.at]).ok()?.to_ascii_lowercase();
        match name.as_str() {
            "" => return self.digits(),
            "pi" => return Some(std::f64::consts::PI),
            _ => {}
        }
        if !self.eat(b'(') {
            return None;
        }
        let x = self.sum()?;
        let mut more = vec![];
        while self.eat(b',') {
            more.push(self.sum()?);
        }
        if !self.eat(b')') {
            return None;
        }
        match (name.as_str(), &more[..]) {
            ("min", _) => return Some(more.iter().fold(x, |a, b| a.min(*b))),
            ("max", _) => return Some(more.iter().fold(x, |a, b| a.max(*b))),
            ("atan2", [b]) => return Some(x.atan2(*b).to_degrees()),
            (_, []) => {}
            _ => return None,
        }
        // 0 and 1 where they belong, not 6e-17.
        let clean = |v: f64| if v.abs() < 1e-15 { 0.0 } else { v };
        Some(match name.as_str() {
            "sqrt" => x.sqrt(),
            "abs" => x.abs(),
            "round" => x.round(),
            "floor" => (x + 1e-9).floor(),
            "ceil" => (x - 1e-9).ceil(),
            "sin" => clean(x.to_radians().sin()),
            "cos" => clean(x.to_radians().cos()),
            "tan" if clean(x.to_radians().cos()) == 0.0 => return None,
            "tan" => clean(x.to_radians().tan()),
            "asin" => x.asin().to_degrees(),
            "acos" => x.acos().to_degrees(),
            "atan" => x.atan().to_degrees(),
            _ => return None,
        })
    }
    fn digits(&mut self) -> Option<f64> {
        let from = self.at;
        let run = |c: &mut Self| {
            while c.s.get(c.at).is_some_and(|b| b.is_ascii_digit() || *b == b'.') {
                c.at += 1;
            }
        };
        run(self);
        // 1e3, 1e-3
        if self.at > from && matches!(self.s.get(self.at), Some(b'e' | b'E')) {
            let sign = matches!(self.s.get(self.at + 1), Some(b'+' | b'-')) as usize;
            if self.s.get(self.at + 1 + sign).is_some_and(u8::is_ascii_digit) {
                self.at += 1 + sign;
                run(self);
            }
        }
        std::str::from_utf8(&self.s[from..self.at]).ok()?.parse().ok()
    }
}

pub fn is_point(s: &str) -> bool {
    s.starts_with('@') || s.contains(',') || s.contains('<')
}

/// `x,y`, `d<angle`, and both relative to `last` with a leading `@`.
pub fn point(s: &str, last: Option<Vec2>) -> Option<Vec2> {
    let (rel, body) = match s.strip_prefix('@') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let v = if rel && body.is_empty() {
        Vec2::ZERO
    } else if let Some((d, a)) = body.split_once('<') {
        Vec2::polar(number(a)?.to_radians(), number(d)?)
    } else {
        let mut it = crate::vars::parts(body, |c| c == ',').into_iter();
        let p = vec2(number(it.next()?)?, number(it.next()?)?);
        // A z value is accepted and dropped.
        if let Some(z) = it.next() {
            number(z)?;
        }
        if it.next().is_some() {
            return None;
        }
        p
    };
    Some(if rel { last.unwrap_or_default() + v } else { v })
}

const NAMES: [(&str, &str); 7] =
    [("red", "赤"), ("yellow", "黄"), ("green", "緑"), ("cyan", "水色"), ("blue", "青"), ("magenta", "紫"), ("white", "白")];

/// Index, name, `#rrggbb`, `r,g,b`, BYLAYER or BYBLOCK.
pub fn color(s: &str) -> Option<Color> {
    let l = s.trim().to_lowercase();
    if let Some(i) = NAMES.iter().position(|n| n.0 == l || n.1 == l) {
        return Some(Color::Aci(i as u8 + 1));
    }
    match l.as_str() {
        "bylayer" | "by layer" => return Some(Color::ByLayer),
        "byblock" | "by block" => return Some(Color::ByBlock),
        _ => {}
    }
    if let Some(h) = l.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
        return Some(Color::True(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)));
    }
    if l.contains(',') {
        let v: Vec<u8> = l.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        return (v.len() == 3).then(|| Color::True(Rgb(v[0], v[1], v[2])));
    }
    l.parse::<u8>().ok().filter(|i| *i > 0).map(Color::Aci)
}

pub fn color_name(c: Color) -> String {
    match c {
        Color::ByLayer => "ByLayer".into(),
        Color::ByBlock => "ByBlock".into(),
        Color::Aci(i) => i.to_string(),
        Color::True(c) => format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2),
    }
}

/// Shortest decimal text with at most four digits after the point.
pub fn fmt(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

pub fn fmt_point(p: Vec2) -> String {
    format!("{}, {}", fmt(p.x), fmt(p.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates() {
        let l = Some(vec2(10., 10.));
        assert_eq!(point("5,6", l), Some(vec2(5., 6.)));
        assert_eq!(point("@5,-6", l), Some(vec2(15., 4.)));
        assert!(point("@10<90", l).unwrap().near(vec2(10., 20.), 1e-9));
        assert_eq!(point("@", l), l);
        for bad in ["", "5", "a,b", "1,2,3,4", "1,inf", "<", "@,"] {
            assert_eq!(point(bad, l), None, "{bad}");
        }
        assert_eq!(normalize("＠１０，−５"), "@10,-5");
        assert_eq!((number("1/2"), number("nan"), number("1/0")), (Some(0.5), None, None));
        assert_eq!(point("3*910,1820/2", l), Some(vec2(2730., 910.)));
        assert_eq!(point("max(1,2),3", l), Some(vec2(2., 3.)));
        assert!(point("@sqrt(2)*50<45", l).unwrap().near(vec2(60., 60.), 1e-9));
    }

    #[test]
    fn calculations() {
        for (s, v) in [
            ("1820/2", 910.0),
            ("1+2*3", 7.0),
            ("(1+2)*3", 9.0),
            ("10-4-3", 3.0),
            ("2^3^2", 512.0),
            ("-2^2", -4.0),
            ("2^-1", 0.5),
            ("-5", -5.0),
            ("+5", 5.0),
            ("--5", 5.0),
            ("1e3", 1000.0),
            ("1.5E-1", 0.15),
            (".5", 0.5),
            ("5.", 5.0),
            (" 1 / 2 ", 0.5),
            ("sin(30)", 0.5),
            ("cos(90)", 0.0),
            ("tan(45)", 1.0),
            ("atan(1)", 45.0),
            ("SQRT(9)", 3.0),
            ("2*pi", std::f64::consts::TAU),
            ("7%3", 1.0),
            ("-1 % 4", 3.0),
            ("max(1, 5, 3)-min(2,1)", 4.0),
            ("atan2(1,-1)", 135.0),
            ("round(2.5)+floor(2.9)+ceil(2.1)", 8.0),
            ("ceil(0.1*3/0.1)", 3.0),
        ] {
            assert!(number(s).is_some_and(|n| (n - v).abs() < 1e-12), "{s}: {:?}", number(s));
        }
        for s in ["", " ", "1+", "*2", "(1", "1)", "1 2", "1.2.3", "e3", "1e", "2pi", "foo(1)", "sqrt", "sqrt(-1)", "tan(90)", "inf", "1/(2-2)", "5%0", "sqrt(1,2)", "max()", "atan2(1)", "0x10", "９"] {
            assert_eq!(number(s), None, "{s}");
        }
        assert_eq!(number(&"(".repeat(100_000)), None);
        assert_eq!(number(&"-".repeat(100_000)), None);
        assert_eq!(number(&normalize("（３＋４）×１０÷２")), Some(35.0));
    }

    #[test]
    fn colors() {
        assert_eq!(color("赤"), Some(Color::Aci(1)));
        assert_eq!(color("#ff8000"), Some(Color::True(Rgb(255, 128, 0))));
        assert_eq!((color("0"), color("256"), color("1,2")), (None, None, None));
    }
}
