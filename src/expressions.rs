//! Scalar expression v1: bounded deterministic arithmetic, no interpreter or I/O.
use crate::{
    document::{Layer, Time},
    error, Result,
};
use serde::{Deserialize, Serialize};
pub const PROPERTIES: [&str; 6] = [
    "positionX",
    "positionY",
    "scaleX",
    "scaleY",
    "rotation",
    "opacity",
];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expression {
    pub version: u32,
    pub enabled: bool,
    pub source: String,
}
#[derive(Clone, Debug)]
enum Node {
    Number(f64),
    Name(String),
    Unary(Box<Node>),
    Binary(u8, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}
struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    nodes: usize,
}
fn fail(message: &str) -> crate::Error {
    error("EXPRESSION_ERROR", "expression", message)
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.at).copied()
    }
    fn expr(&mut self, minimum: u8, depth: usize) -> Result<Node> {
        self.nodes += 1;
        if self.nodes > 256 || depth > 32 {
            return Err(fail("Expression complexity limit exceeded"));
        }
        let mut left = match self.peek() {
            Some(b'+') => {
                self.at += 1;
                self.expr(3, depth + 1)?
            }
            Some(b'-') => {
                self.at += 1;
                Node::Unary(Box::new(self.expr(3, depth + 1)?))
            }
            Some(b'(') => {
                self.at += 1;
                let n = self.expr(0, depth + 1)?;
                if self.peek() != Some(b')') {
                    return Err(fail("Expected closing parenthesis"));
                }
                self.at += 1;
                n
            }
            Some(b'0'..=b'9' | b'.') => {
                let start = self.at;
                while self
                    .bytes
                    .get(self.at)
                    .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
                {
                    self.at += 1;
                }
                let v: f64 = std::str::from_utf8(&self.bytes[start..self.at])
                    .unwrap()
                    .parse()
                    .map_err(|_| fail("Invalid number"))?;
                if !v.is_finite() {
                    return Err(fail("Number must be finite"));
                }
                Node::Number(v)
            }
            Some(b'a'..=b'z' | b'A'..=b'Z') => {
                let start = self.at;
                while self
                    .bytes
                    .get(self.at)
                    .is_some_and(u8::is_ascii_alphanumeric)
                {
                    self.at += 1;
                }
                let name = std::str::from_utf8(&self.bytes[start..self.at])
                    .unwrap()
                    .to_string();
                if self.peek() == Some(b'(') {
                    self.at += 1;
                    let mut args = vec![];
                    if self.peek() != Some(b')') {
                        loop {
                            args.push(self.expr(0, depth + 1)?);
                            if args.len() > 3 {
                                return Err(fail("At most three arguments"));
                            }
                            if self.peek() != Some(b',') {
                                break;
                            }
                            self.at += 1;
                        }
                    }
                    if self.peek() != Some(b')') {
                        return Err(fail("Expected closing parenthesis"));
                    }
                    self.at += 1;
                    let arity = match name.as_str() {
                        "sin" | "cos" | "abs" | "floor" | "noise" | "loop" => 1,
                        "min" | "max" => 2,
                        "clamp" => 3,
                        _ => return Err(fail("Unknown function")),
                    };
                    if args.len() != arity {
                        return Err(fail("Wrong function argument count"));
                    }
                    Node::Call(name, args)
                } else {
                    if !["time", "value", "pi"].contains(&name.as_str())
                        && !PROPERTIES.contains(&name.as_str())
                    {
                        return Err(fail("Unknown property or variable"));
                    }
                    Node::Name(name)
                }
            }
            _ => return Err(fail("Expected number, property, or function")),
        };
        while let Some(op) = self.peek() {
            let precedence = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' | b'%' => 2,
                _ => break,
            };
            if precedence < minimum {
                break;
            }
            self.at += 1;
            left = Node::Binary(
                op,
                Box::new(left),
                Box::new(self.expr(precedence + 1, depth + 1)?),
            );
        }
        Ok(left)
    }
}
fn parse(source: &str) -> Result<Node> {
    if source.len() > 1024 || !source.is_ascii() {
        return Err(fail("Use at most 1024 ASCII expression characters"));
    }
    let mut p = Parser {
        bytes: source.as_bytes(),
        at: 0,
        nodes: 0,
    };
    let node = p.expr(0, 0)?;
    if p.peek().is_some() {
        return Err(fail("Unexpected trailing input"));
    }
    Ok(node)
}

/// Validate expression syntax for inline value editors before saving it.
pub fn validate_source(source: &str) -> Result<()> {
    parse(source).map(|_| ())
}
pub fn field_source(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('=').map_or(text, str::trim_start)
}

fn refs(node: &Node, names: &mut Vec<String>) {
    match node {
        Node::Name(n) if PROPERTIES.contains(&n.as_str()) => names.push(n.clone()),
        Node::Unary(n) => refs(n, names),
        Node::Binary(_, a, b) => {
            refs(a, names);
            refs(b, names);
        }
        Node::Call(_, args) => {
            for a in args {
                refs(a, names);
            }
        }
        _ => (),
    }
}
pub fn validate(layer: &Layer) -> Result<()> {
    if layer.expressions.len() > PROPERTIES.len() {
        return Err(fail("Too many expressions"));
    }
    for (p, e) in &layer.expressions {
        if e.version != 1 || !PROPERTIES.contains(&p.as_str()) {
            return Err(fail("Unsupported expression version/property"));
        }
        parse(&e.source)?;
    }
    fn visit(layer: &Layer, p: &str, stack: &mut Vec<String>) -> Result<()> {
        let Some(e) = layer.expressions.get(p).filter(|e| e.enabled) else {
            return Ok(());
        };
        if stack.iter().any(|v| v == p) {
            return Err(fail(
                "Cyclic property reference; use value for authored keys",
            ));
        }
        stack.push(p.into());
        let mut names = vec![];
        refs(&parse(&e.source)?, &mut names);
        names.sort();
        names.dedup();
        for n in names {
            visit(layer, &n, stack)?;
        }
        stack.pop();
        Ok(())
    }
    for p in layer.expressions.keys() {
        visit(layer, p, &mut vec![])?;
    }
    Ok(())
}
fn base(layer: &Layer, property: &str, time: Time) -> Result<f64> {
    let mut raw = layer.clone();
    raw.expressions.clear();
    raw.render_time = None;
    crate::evaluate::value(&raw, property, time)?
        .as_f64()
        .ok_or_else(|| fail("Expected scalar authored value"))
}
fn resolve(
    layer: &Layer,
    property: &str,
    time: Time,
    stack: &mut Vec<String>,
    budget: &mut usize,
) -> Result<f64> {
    let Some(e) = layer.expressions.get(property).filter(|e| e.enabled) else {
        return base(layer, property, time);
    };
    if stack.iter().any(|s| s == property) || stack.len() >= 8 {
        return Err(fail("Cyclic property reference"));
    }
    stack.push(property.into());
    let value = eval(
        &parse(&e.source)?,
        time,
        &mut |name, budget| match name {
            "value" => base(layer, property, time),
            _ => resolve(layer, name, time, stack, budget),
        },
        &mut |time| base(layer, property, time),
        budget,
    )?;
    stack.pop();
    crate::document::property_value(property, &serde_json::json!(value))
        .map_err(|_| fail("Expression result is outside the property range"))?;
    Ok(value)
}
fn eval(
    n: &Node,
    time: Time,
    resolve_name: &mut dyn FnMut(&str, &mut usize) -> Result<f64>,
    repeat_value: &mut dyn FnMut(Time) -> Result<f64>,
    budget: &mut usize,
) -> Result<f64> {
    if *budget == 0 {
        return Err(fail("Evaluation budget exceeded"));
    }
    *budget -= 1;
    let v = match n {
        Node::Number(v) => *v,
        Node::Name(n) => match n.as_str() {
            "time" => time.num as f64 / time.den as f64,
            "pi" => std::f64::consts::PI,
            _ => resolve_name(n, budget)?,
        },
        Node::Unary(n) => -eval(n, time, resolve_name, repeat_value, budget)?,
        Node::Binary(op, a, b) => {
            let a = eval(a, time, resolve_name, repeat_value, budget)?;
            let b = eval(b, time, resolve_name, repeat_value, budget)?;
            match op {
                b'+' => a + b,
                b'-' => a - b,
                b'*' => a * b,
                b'/' => a / b,
                _ => a % b,
            }
        }
        Node::Call(name, args) => {
            let mut values = vec![];
            for a in args {
                values.push(eval(a, time, resolve_name, repeat_value, budget)?);
            }
            let a = values[0];
            match name.as_str() {
                "sin" => a.sin(),
                "cos" => a.cos(),
                "abs" => a.abs(),
                "floor" => a.floor(),
                "min" => a.min(values[1]),
                "max" => a.max(values[1]),
                "clamp" => {
                    if values[1] > values[2] {
                        return Err(fail("Clamp minimum exceeds maximum"));
                    }
                    a.clamp(values[1], values[2])
                }
                "noise" => {
                    let mut x = a.to_bits().wrapping_add(0x9e3779b97f4a7c15);
                    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
                    ((x ^ (x >> 31)) >> 11) as f64 / ((1_u64 << 53) - 1) as f64 * 2. - 1.
                }
                "loop" => {
                    if a <= 0. || a > 86400. {
                        return Err(fail(
                            "Loop duration must be positive seconds, at most one day",
                        ));
                    }
                    let seconds = (time.num as f64 / time.den as f64).rem_euclid(a);
                    let t = Time::new((seconds * 1_000_000.).round() as i64, 1_000_000)?;
                    repeat_value(t)?
                }
                _ => unreachable!(),
            }
        }
    };
    if !v.is_finite() {
        return Err(fail("Non-finite result (check division by zero)"));
    }
    Ok(v)
}
pub(crate) fn validate_parameter_expression(expression: &Expression) -> Result<()> {
    if expression.version != 1 {
        return Err(fail("Unsupported effect expression version"));
    }
    let mut properties = vec![];
    refs(&parse(&expression.source)?, &mut properties);
    if !properties.is_empty() {
        return Err(fail(
            "Effect formulas use time and value, without layer property references",
        ));
    }
    Ok(())
}

pub(crate) fn sample_parameter_expression(
    expression: &Expression,
    time: Time,
    authored_value: impl Fn(Time) -> f64,
) -> Result<f64> {
    eval(
        &parse(&expression.source)?,
        time,
        &mut |name, _| {
            if name == "value" {
                Ok(authored_value(time))
            } else {
                Err(fail("Effect formulas use time and value"))
            }
        },
        &mut |time| Ok(authored_value(time)),
        &mut 4096,
    )
}

/// Errors preserve the authored animation. The editor exposes the same diagnostic.
pub fn value(layer: &Layer, property: &str, time: Time, fallback: f64) -> f64 {
    if !layer.expressions.get(property).is_some_and(|e| e.enabled) {
        return fallback;
    }
    diagnostic(layer, property, time).unwrap_or(fallback)
}
pub fn diagnostic(layer: &Layer, property: &str, time: Time) -> Result<f64> {
    resolve(
        layer,
        property,
        layer.render_time.unwrap_or(time).validated()?,
        &mut vec![],
        &mut 4096,
    )
}
