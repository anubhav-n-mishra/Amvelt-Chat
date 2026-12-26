use serde_json::{Value as V, json};
use std::collections::BTreeMap;

pub type State = BTreeMap<String, V>;
pub type Result<T> = std::result::Result<T, String>;
pub const ITEMS: usize = 2048;

#[derive(Clone, Debug, serde::Serialize)]
pub enum Expr {
    Literal(V),
    Var(String),
    Call(String, Vec<Expr>),
}

pub fn number(v: &V) -> Result<f64> {
    v.as_f64().ok_or_else(|| "Expected number".into())
}
pub fn truth(v: &V) -> bool {
    match v {
        V::Bool(b) => *b,
        V::Number(n) => n.as_f64() != Some(0.),
        V::String(s) => !s.is_empty(),
        V::Null => false,
        _ => true,
    }
}
pub fn display(v: &V) -> String {
    match v {
        V::String(s) => s.clone(),
        V::Number(n) => {
            let n = n.as_f64().unwrap_or_default();
            if n.abs() > 1e12 {
                format!("{n:.4e}")
            } else {
                format!("{n:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .into()
            }
        }
        _ => v.to_string(),
    }
}
pub fn valid(v: &V) -> bool {
    match v {
        V::Bool(_) | V::Number(_) => true,
        V::String(s) => s.len() <= 4096,
        V::Array(a) => a.len() <= ITEMS && a.iter().all(|x| !x.is_array() && valid(x)),
        _ => false,
    }
}

struct Parser<'a> {
    s: &'a str,
    count: usize,
}
impl<'a> Parser<'a> {
    fn eat(&mut self, s: &str) -> bool {
        self.s = self.s.trim_start();
        if let Some(rest) = self.s.strip_prefix(s) {
            self.s = rest;
            true
        } else {
            false
        }
    }
    fn parse(&mut self, min: u8, depth: u8) -> Result<Expr> {
        self.count += 1;
        if depth > 20 || self.count > 128 {
            return Err("Expression limit exceeded".into());
        }
        self.s = self.s.trim_start();
        let mut lhs = if self.eat("(") {
            let e = self.parse(0, depth + 1)?;
            if !self.eat(")") {
                return Err("Expected )".into());
            }
            e
        } else if self.eat("-") {
            Expr::Call("neg".into(), vec![self.parse(8, depth + 1)?])
        } else if self.eat("!") {
            Expr::Call("!".into(), vec![self.parse(8, depth + 1)?])
        } else if self.eat("'") {
            let (s, tail) = self.s.split_once('\'').ok_or("Missing quote")?;
            self.s = tail;
            Expr::Literal(json!(s))
        } else if self.eat("[") {
            Expr::Call("list".into(), self.arguments("]", depth)?)
        } else {
            let token = self
                .s
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.')
                .next()
                .unwrap();
            if token.is_empty() {
                return Err("Expected value".into());
            }
            self.s = &self.s[token.len()..];
            if let Ok(n) = token.parse::<f64>() {
                if !n.is_finite() {
                    return Err("Invalid number".into());
                }
                Expr::Literal(json!(n))
            } else if token == "true" || token == "false" {
                Expr::Literal(json!(token == "true"))
            } else if self.eat("(") {
                let args = self.arguments(")", depth)?;
                let arity = match token {
                    "if" | "swap" | "clamp" => 3,
                    "min" | "max" | "at" | "push" | "remove" | "contains" | "index" | "pow" => 2,
                    "round" | "floor" | "ceil" | "sqrt" | "abs" | "sin" | "cos" | "log"
                    | "log2" | "len" | "sort" | "sum" | "range" | "split" | "rainwater" => 1,
                    _ => return Err(format!("Unknown function {token}")),
                };
                if args.len() != arity {
                    return Err(format!("{token} needs {arity} arguments"));
                }
                Expr::Call(token.into(), args)
            } else {
                Expr::Var(
                    token
                        .strip_prefix("state.")
                        .or_else(|| token.strip_prefix("computed."))
                        .unwrap_or(token)
                        .into(),
                )
            }
        };
        loop {
            self.s = self.s.trim_start();
            let Some((op, p)) = [
                ("||", 1),
                ("&&", 2),
                ("==", 3),
                ("!=", 3),
                ("<=", 4),
                (">=", 4),
                ("<", 4),
                (">", 4),
                ("+", 5),
                ("-", 5),
                ("*", 6),
                ("/", 6),
                ("%", 6),
                ("^", 7),
            ]
            .into_iter()
            .find(|(op, p)| *p >= min && self.s.starts_with(op)) else {
                break;
            };
            self.s = &self.s[op.len()..];
            let rhs = self.parse(p + u8::from(op != "^"), depth + 1)?;
            lhs = Expr::Call(op.into(), vec![lhs, rhs]);
        }
        Ok(lhs)
    }
    fn arguments(&mut self, end: &str, depth: u8) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        if !self.eat(end) {
            loop {
                args.push(self.parse(0, depth + 1)?);
                if self.eat(end) {
                    break;
                }
                if !self.eat(",") {
                    return Err("Expected comma".into());
                }
            }
        }
        Ok(args)
    }
}
impl Expr {
    pub fn parse(s: &str) -> Result<Self> {
        if s.len() > 1024 {
            return Err("Expression too long".into());
        }
        let mut p = Parser { s, count: 0 };
        let e = p.parse(0, 0)?;
        if !p.s.trim().is_empty() {
            return Err("Unexpected expression suffix".into());
        }
        Ok(e)
    }
    pub fn check(&self, keys: &State) -> Result<()> {
        match self {
            Self::Var(k) if !keys.contains_key(k) => Err(format!("Unknown variable {k}")),
            Self::Call(_, args) => args.iter().try_for_each(|e| e.check(keys)),
            _ => Ok(()),
        }
    }
    pub fn eval(&self, env: &State) -> Result<V> {
        let mut fuel = 32768;
        self.run(env, &mut fuel)
    }
    fn run(&self, env: &State, fuel: &mut usize) -> Result<V> {
        *fuel = fuel.checked_sub(1).ok_or("Expression budget exceeded")?;
        let Self::Call(op, args) = self else {
            return match self {
                Self::Literal(v) => Ok(v.clone()),
                Self::Var(k) => env
                    .get(k)
                    .cloned()
                    .ok_or_else(|| format!("Unknown variable {k}")),
                _ => unreachable!(),
            };
        };
        if op == "if" {
            return args[if truth(&args[0].run(env, fuel)?) {
                1
            } else {
                2
            }]
            .run(env, fuel);
        }
        let a = args
            .iter()
            .map(|e| e.run(env, fuel))
            .collect::<Result<Vec<_>>>()?;
        let num = |i: usize| number(&a[i]);
        let idx = |i: usize| -> Result<usize> {
            let n = num(i)?;
            if n < 0. || n.fract() != 0. || n > ITEMS as f64 {
                Err("Invalid index".into())
            } else {
                Ok(n as usize)
            }
        };
        let arr = || a[0].as_array().ok_or_else(|| "Expected array".to_string());
        let eq = |x: &V, y: &V| x == y || (x.is_number() && x.as_f64() == y.as_f64());
        let value = match op.as_str() {
            "list" => V::Array(a),
            "!" => json!(!truth(&a[0])),
            "&&" => json!(truth(&a[0]) && truth(&a[1])),
            "||" => json!(truth(&a[0]) || truth(&a[1])),
            "==" => json!(eq(&a[0], &a[1])),
            "!=" => json!(!eq(&a[0], &a[1])),
            "<" => json!(num(0)? < num(1)?),
            ">" => json!(num(0)? > num(1)?),
            "<=" => json!(num(0)? <= num(1)?),
            ">=" => json!(num(0)? >= num(1)?),
            "+" if a[0].is_string() || a[1].is_string() => json!(display(&a[0]) + &display(&a[1])),
            "len" => json!(if let Some(s) = a[0].as_str() {
                s.chars().count()
            } else {
                arr()?.len()
            }),
            "range" => json!((0..idx(0)?).collect::<Vec<_>>()),
            "rainwater" => {
                let heights = arr()?.iter().map(number).collect::<Result<Vec<_>>>()?;
                if heights.iter().any(|&height| height < 0.) {
                    return Err("Heights must be nonnegative".into());
                }
                let mut left = 0_f64;
                let mut levels = Vec::with_capacity(heights.len());
                for &height in &heights {
                    left = left.max(height);
                    levels.push(left);
                }
                let mut right = 0_f64;
                for (level, &height) in levels.iter_mut().zip(&heights).rev() {
                    right = right.max(height);
                    *level = level.min(right) - height;
                }
                json!(levels)
            }
            "split" => V::Array(
                a[0].as_str()
                    .ok_or("Expected text")?
                    .split(',')
                    .map(|s| {
                        s.trim()
                            .parse::<f64>()
                            .map(|n| json!(n))
                            .map_err(|_| "Expected comma-separated numbers".to_string())
                    })
                    .collect::<Result<_>>()?,
            ),
            "at" => arr()?.get(idx(1)?).cloned().ok_or("Index out of range")?,
            "index" | "contains" => {
                let pos = arr()?.iter().position(|v| eq(v, &a[1]));
                if op == "index" {
                    json!(pos.map_or(-1, |i| i as i32))
                } else {
                    json!(pos.is_some())
                }
            }
            "sum" => json!(
                arr()?
                    .iter()
                    .map(number)
                    .collect::<Result<Vec<_>>>()?
                    .iter()
                    .sum::<f64>()
            ),
            "push" | "remove" | "swap" | "sort" => {
                let mut list = arr()?.clone();
                match op.as_str() {
                    "push" => list.push(a[1].clone()),
                    "remove" => {
                        let i = idx(1)?;
                        if i < list.len() {
                            list.remove(i);
                        }
                    }
                    "swap" => {
                        let (i, j) = (idx(1)?, idx(2)?);
                        if i >= list.len() || j >= list.len() {
                            return Err("Index out of range".into());
                        }
                        list.swap(i, j);
                    }
                    _ => {
                        if !list.iter().all(V::is_number) {
                            return Err("Expected numeric array".into());
                        }
                        list.sort_by(|x, y| x.as_f64().unwrap().total_cmp(&y.as_f64().unwrap()));
                    }
                }
                V::Array(list)
            }
            _ => json!(match op.as_str() {
                "neg" => -num(0)?,
                "+" => num(0)? + num(1)?,
                "-" => num(0)? - num(1)?,
                "*" => num(0)? * num(1)?,
                "/" => num(0)? / num(1)?,
                "%" => num(0)? % num(1)?,
                "^" | "pow" => num(0)?.powf(num(1)?),
                "min" => num(0)?.min(num(1)?),
                "max" => num(0)?.max(num(1)?),
                "clamp" => num(0)?.max(num(1)?).min(num(2)?),
                "abs" => num(0)?.abs(),
                "sqrt" => num(0)?.sqrt(),
                "round" => num(0)?.round(),
                "ceil" => num(0)?.ceil(),
                "floor" => num(0)?.floor(),
                "sin" => num(0)?.sin(),
                "cos" => num(0)?.cos(),
                "log" => num(0)?.ln(),
                "log2" => num(0)?.log2(),
                _ => return Err("Invalid operator".into()),
            }),
        };
        if valid(&value) {
            Ok(value)
        } else {
            Err("Invalid or oversized result".into())
        }
    }
}
