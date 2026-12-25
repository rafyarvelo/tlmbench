//! The syntax tree.

use std::fmt;

use thiserror::Error;

/// A problem in an expression's text: a message and the character (counted in characters) it points at.
#[derive(Clone, Debug, PartialEq, Error)]
#[error("{msg} (at {at})")]
pub struct ExprError {
    pub msg: String,
    pub at: usize,
}

impl ExprError {
    pub fn new(msg: impl Into<String>, at: usize) -> Self {
        Self { msg: msg.into(), at }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    /// A duration in seconds, written `30d`, `5s`, `250ms`; `text` is as typed.
    Dur {
        secs: f64,
        text: String,
    },
    /// A value label in single quotes: `state == 'flight'`.
    Label {
        text: String,
        at: usize,
    },
    /// A channel name, bare or quoted; may hold alternatives `a|b`.
    Name {
        name: String,
        at: usize,
    },
    Un {
        op: UnOp,
        a: Box<Expr>,
    },
    Bin {
        op: BinOp,
        a: Box<Expr>,
        b: Box<Expr>,
    },
    Call {
        f: String,
        args: Vec<Expr>,
        at: usize,
    },
}

impl Expr {
    /// A copy with each name `f(name, position)` answers for replaced by what it returns.
    pub fn map_names(&self, f: &mut dyn FnMut(&str, usize) -> Option<Expr>) -> Expr {
        match self {
            Expr::Name { name, at } => f(name, *at).unwrap_or_else(|| self.clone()),
            Expr::Un { op, a } => Expr::Un { op: *op, a: Box::new(a.map_names(f)) },
            Expr::Bin { op, a, b } => Expr::Bin { op: *op, a: Box::new(a.map_names(f)), b: Box::new(b.map_names(f)) },
            Expr::Call { f: name, args, at } => {
                Expr::Call { f: name.clone(), args: args.iter().map(|a| a.map_names(f)).collect(), at: *at }
            }
            _ => self.clone(),
        }
    }

    /// Whether it has a call that `f(function, arguments)` answers for.
    pub fn calls(&self, f: &dyn Fn(&str, usize) -> bool) -> bool {
        match self {
            Expr::Un { a, .. } => a.calls(f),
            Expr::Bin { a, b, .. } => a.calls(f) || b.calls(f),
            Expr::Call { f: name, args, .. } => f(name, args.len()) || args.iter().any(|a| a.calls(f)),
            _ => false,
        }
    }

    /// Whether its values depend on a channel's value labels or limits (`mode == 'cruise'`, `past_warn(x)`).
    pub fn reads_labels_or_limits(&self) -> bool {
        match self {
            Expr::Label { .. } => true,
            Expr::Un { a, .. } => a.reads_labels_or_limits(),
            Expr::Bin { a, b, .. } => a.reads_labels_or_limits() || b.reads_labels_or_limits(),
            Expr::Call { f, args, .. } => f.starts_with("past_") || args.iter().any(Expr::reads_labels_or_limits),
            Expr::Num(_) | Expr::Dur { .. } | Expr::Name { .. } => false,
        }
    }

    /// The channel names the expression reads, in order of first use.
    pub fn names(&self) -> Vec<&str> {
        fn walk<'a>(e: &'a Expr, out: &mut Vec<&'a str>) {
            match e {
                Expr::Name { name, .. } if !out.contains(&name.as_str()) => out.push(name),
                Expr::Un { a, .. } => walk(a, out),
                Expr::Bin { a, b, .. } => {
                    walk(a, out);
                    walk(b, out);
                }
                Expr::Call { args, .. } => args.iter().for_each(|a| walk(a, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(self, &mut out);
        out
    }
}

impl BinOp {
    /// Its sign, and how tightly it binds (as the parser reads it).
    fn sign(self) -> (&'static str, u8) {
        match self {
            BinOp::Or => ("||", 1),
            BinOp::And => ("&&", 2),
            BinOp::Lt => ("<", 3),
            BinOp::Le => ("<=", 3),
            BinOp::Gt => (">", 3),
            BinOp::Ge => (">=", 3),
            BinOp::Eq => ("==", 3),
            BinOp::Ne => ("!=", 3),
            BinOp::Add => ("+", 4),
            BinOp::Sub => ("-", 4),
            BinOp::Mul => ("*", 5),
            BinOp::Div => ("/", 5),
            BinOp::Rem => ("%", 5),
            BinOp::Pow => ("^", 7),
        }
    }
}

impl fmt::Display for Expr {
    /// The expression as text that parses to the same tree, with brackets only where they are needed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn put(e: &Expr, min: u8, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let binds = match e {
                Expr::Bin { op, .. } => op.sign().1,
                Expr::Un { .. } => 6,
                Expr::Num(v) if v.is_sign_negative() => 6,
                _ => 9,
            };
            if binds < min {
                f.write_str("(")?;
            }
            match e {
                Expr::Num(v) => write!(f, "{v}")?,
                Expr::Dur { text, .. } => f.write_str(text)?,
                Expr::Label { text, .. } => write!(f, "'{text}'")?,
                Expr::Name { name, .. } => {
                    let bare = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                        && !matches!(name.as_str(), "pi" | "e");
                    match (bare, name.contains('"')) {
                        (true, _) => f.write_str(name)?,
                        (_, false) => write!(f, "\"{name}\"")?,
                        _ => write!(f, "`{name}`")?,
                    }
                }
                Expr::Un { op, a } => {
                    f.write_str(if *op == UnOp::Neg { "-" } else { "!" })?;
                    put(a, 6, f)?;
                }
                Expr::Bin { op, a, b } => {
                    let (sign, p) = op.sign();
                    // a ^ b ^ c is a ^ (b ^ c); the others read left to right
                    let right = *op == BinOp::Pow;
                    put(a, if right { p + 1 } else { p }, f)?;
                    if right {
                        f.write_str(sign)?
                    } else {
                        write!(f, " {sign} ")?
                    }
                    put(b, if right { p } else { p + 1 }, f)?;
                }
                Expr::Call { f: name, args, .. } => {
                    write!(f, "{name}(")?;
                    for (k, a) in args.iter().enumerate() {
                        if k > 0 {
                            f.write_str(", ")?;
                        }
                        put(a, 0, f)?;
                    }
                    f.write_str(")")?;
                }
            }
            if binds < min { f.write_str(")") } else { Ok(()) }
        }
        put(self, 0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn what_reads_labels_or_limits() {
        for t in ["mode == 'cruise'", "-(1 + PAST_WARN(x))", "if(a > 1, past_alarm(b), 0)", "max(mode == 'a')"] {
            assert!(parse(t).unwrap().reads_labels_or_limits(), "{t}");
        }
        for t in ["a + 2 * max(b)", "\"past_warn\" + 1", "rate(a) > 5s"] {
            assert!(!parse(t).unwrap().reads_labels_or_limits(), "{t}");
        }
    }

    /// `e` without where each name stood in the text.
    fn bare(e: &Expr) -> String {
        let t = format!("{e:?}");
        let mut out = String::new();
        let mut rest = t.as_str();
        while let Some(k) = rest.find("at: ") {
            out += &rest[..k];
            rest = rest[k + 4..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out + rest
    }

    #[test]
    fn an_expression_as_text_parses_to_itself() {
        for (src, text) in [
            ("a+b*c", "a + b * c"),
            ("(a+b)*c", "(a + b) * c"),
            ("a-(b-c)", "a - (b - c)"),
            ("a-b-c", "a - b - c"),
            ("a^b^c", "a^b^c"),
            ("(a^b)^c", "(a^b)^c"),
            ("-a^2", "-a^2"),
            ("(-a)^2", "(-a)^2"),
            ("!(a > 1 && b < 2) || c", "!(a > 1 && b < 2) || c"),
            ("max( x , 2.5 ) < 30d", "max(x, 2.5) < 30d"),
            ("\"Battery power\" / gps.alt", "\"Battery power\" / gps.alt"),
            ("mode == 'Mission'", "mode == 'Mission'"),
            ("a%2 != 0 && b>=1 && c<=2", "a % 2 != 0 && b >= 1 && c <= 2"),
            ("`5\" tube` > 1", "`5\" tube` > 1"),
        ] {
            let e = parse(src).unwrap();
            assert_eq!(e.to_string(), text);
            assert_eq!(bare(&parse(text).unwrap()), bare(&e), "{src}");
        }
    }
}
