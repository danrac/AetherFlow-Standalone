//! Scalar v1 and typed Source Text v2 expressions: bounded deterministic arithmetic, no interpreter or I/O.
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
    Text(String),
    Name(String),
    Unary(Box<Node>),
    Binary(u8, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}
struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    nodes: usize,
    text_mode: bool,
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
            Some(b'"') if self.text_mode => {
                // JSON string escaping provides a bounded, Unicode-safe literal
                // syntax without accepting any scripting constructs.
                let start = self.at;
                self.at += 1;
                loop {
                    match self.bytes.get(self.at).copied() {
                        Some(b'"') => { self.at += 1; break; }
                        Some(b'\\') => {
                            self.at += 2;
                            if self.at > self.bytes.len() {
                                return Err(fail("Unterminated string literal"));
                            }
                        }
                        Some(_) => self.at += 1,
                        None => return Err(fail("Unterminated string literal")),
                    }
                }
                let text: String = serde_json::from_slice(&self.bytes[start..self.at])
                    .map_err(|_| fail("Invalid JSON string literal or escape"))?;
                check_text(&text)?;
                Node::Text(text)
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
                        "sin" | "cos" | "abs" | "floor" | "noise" => 1,
                        "loop" if !self.text_mode => 1,
                        "format" | "pad" if self.text_mode => 2,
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
                        && !(self.text_mode && name == "frame")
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
    parse_mode(source, false)
}
fn parse_mode(source: &str, text_mode: bool) -> Result<Node> {
    let mut p = Parser {
        bytes: source.as_bytes(),
        at: 0,
        nodes: 0,
        text_mode,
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
    if layer.expressions.len() > PROPERTIES.len() + 1 {
        return Err(fail("Too many expressions"));
    }
    for (p, e) in &layer.expressions {
        if p == "sourceText" && e.version == 2 {
            validate_text_source(&e.source)?;
            continue;
        }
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
        refs(&if p == "sourceText" { parse_text(&e.source)? } else { parse(&e.source)? }, &mut names);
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
        Node::Text(_) => return Err(fail("String is not a scalar number")),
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


const MAX_TEXT_SOURCE_BYTES: usize = 4096;
const MAX_TEXT_RESULT_BYTES: usize = 16384;

fn check_text(text: &str) -> Result<()> {
    if text.len() > MAX_TEXT_RESULT_BYTES {
        return Err(fail("Source Text expression exceeds 16,384 UTF-8 bytes"));
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n'|'\r'|'\t')) {
        return Err(fail("Unsupported control character in Source Text"));
    }
    Ok(())
}

fn parse_text(source: &str) -> Result<Node> {
    if source.len() > MAX_TEXT_SOURCE_BYTES {
        return Err(fail("Use at most 4096 UTF-8 expression bytes"));
    }
    let node = parse_mode(source, true)?;
    if text_type(&node)? != TextType::Text {
        return Err(fail("Source Text expression must return a string; use format(number, digits)"));
    }
    Ok(node)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextType { Number, Text }

fn text_type(node: &Node) -> Result<TextType> {
    use TextType::*;
    match node {
        Node::Number(_) => Ok(Number),
        Node::Text(_) => Ok(Text),
        Node::Name(name) => Ok(if name=="value" { Text } else { Number }),
        Node::Unary(inner) => {
            if text_type(inner)? == Number { Ok(Number) } else { Err(fail("Unary arithmetic requires a number")) }
        }
        Node::Binary(op,a,b) => {
            let a=text_type(a)?;
            let b=text_type(b)?;
            match (*op, a, b) {
                (b'+', Text, Text) => Ok(Text),
                (_, Number, Number) => Ok(Number),
                _ => Err(fail("Arithmetic requires numbers; string + string concatenates without coercion")),
            }
        }
        Node::Call(name,args) => {
            for arg in args {
                if text_type(arg)?!=Number { return Err(fail("Function arguments must be numeric")); }
            }
            if matches!(name.as_str(), "format"|"pad") { Ok(Text) } else { Ok(Number) }
        }
    }
}

/// Source Text v2 is deliberately typed separately from the legacy scalar v1
/// dialect. Validation catches wrong return types before authoring persists.
pub fn validate_text_source(source: &str) -> Result<()> { parse_text(source).map(|_| ()) }

enum TypedValue { Number(f64), Text(String) }
impl TypedValue {
    fn number(self)->Result<f64> {
        match self { Self::Number(v) if v.is_finite()=>Ok(v), _=>Err(fail("Expected a finite number")) }
    }
    fn finite(number:f64)->Result<Self> {
        if number.is_finite() {Ok(Self::Number(number))} else {Err(fail("Non-finite result (check division by zero)"))}
    }
}
struct TextContext<'a> {
    layer: &'a Layer,
    time: Time,
    frame: i64,
    authored: &'a str,
    budget: usize,
}
fn typed_eval(node:&Node,ctx:&mut TextContext<'_>)->Result<TypedValue>{
    if ctx.budget==0 {return Err(fail("Evaluation budget exceeded"));}
    ctx.budget-=1;
    use TypedValue::*;
    match node {
        Node::Number(v)=>Ok(Number(*v)),
        Node::Text(s)=>Ok(Text(s.clone())),
        Node::Name(name)=>match name.as_str(){
            "value"=>Ok(Text(ctx.authored.to_owned())),
            "time"=>TypedValue::finite(ctx.time.num as f64 / ctx.time.den as f64),
            "frame"=>TypedValue::finite(ctx.frame as f64),
            "pi"=>Ok(Number(std::f64::consts::PI)),
            _=>TypedValue::finite(resolve(ctx.layer,name,ctx.time,&mut vec![],&mut ctx.budget)?),
        },
        Node::Unary(n)=>TypedValue::finite(-typed_eval(n,ctx)?.number()?),
        Node::Binary(op,a,b)=>{
            let a=typed_eval(a,ctx)?;
            let b=typed_eval(b,ctx)?;
            if let (b'+', Text(a),Text(b))=(*op,&a,&b) {
                if a.len().saturating_add(b.len())>MAX_TEXT_RESULT_BYTES {return Err(fail("Source Text expression exceeds 16,384 UTF-8 bytes"));}
                let mut result=a.clone();result.push_str(b);return Ok(Text(result));
            }
            let a=a.number()?;
            let b=b.number()?;
            TypedValue::finite(match op {b'+'=>a+b,b'-'=>a-b,b'*'=>a*b,b'/'=>a/b,_=>a%b})
        }
        Node::Call(name,args)=>{
            let mut values=Vec::with_capacity(args.len());
            for a in args {values.push(typed_eval(a,ctx)?.number()?);}
            let a=values[0];
            let v=match name.as_str(){
                "format"=>{
                    let digits=values[1];
                    if digits.fract()!=0. || !(0. ..=9.).contains(&digits) || a.abs()>1e12{
                        return Err(fail("format(number, digits): finite magnitude <= 10^12; digits must be 0–9"));
                    }
                    return Ok(Text(format!("{:.*}",digits as usize,a)));
                }
                "pad"=>{
                    let width=values[1];
                    if width.fract()!=0. || !(1. ..=16.).contains(&width) || a.fract()!=0. || a.abs()>1e12{
                        return Err(fail("pad(integer, width): magnitude <= 10^12; width must be 1–16"));
                    }
                    return Ok(Text(format!("{:0width$}",a as i64,width=width as usize)));
                }
                "sin"=>a.sin(),"cos"=>a.cos(),"abs"=>a.abs(),"floor"=>a.floor(),
                "min"=>a.min(values[1]),"max"=>a.max(values[1]),
                "clamp"=>{
                    if values[1]>values[2]{return Err(fail("Clamp minimum exceeds maximum"));}
                    a.clamp(values[1],values[2])
                }
                "noise"=> {
                    let mut x=a.to_bits().wrapping_add(0x9e3779b97f4a7c15);
                    x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
                    x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);
                    ((x^(x>>31))>>11) as f64 / ((1_u64<<53)-1) as f64*2.-1.
                }
                _=>return Err(fail("Unsupported text function")),
            };
            TypedValue::finite(v)
        }
    }
}

/// Evaluate a typed Source Text expression from the exact caller-supplied
/// composition time/frame and authored hold value. No wall clock or I/O.
pub fn evaluate_text_source(layer:&Layer,expression:&Expression,time:Time,frame:i64,authored:&str)->Result<String>{
    if expression.version!=2{return Err(fail("Source Text expressions require version 2"));}
    check_text(authored)?;
    let node=parse_text(&expression.source)?;
    if !expression.enabled{return Ok(authored.to_owned());}
    if frame.unsigned_abs()>(1u64<<53){return Err(fail("Frame exceeds exact numeric range"));}
    let mut ctx=TextContext{layer,time:time.validated()?,frame,authored,budget:4096};
    match typed_eval(&node,&mut ctx)?{
        TypedValue::Text(text)=>{check_text(&text)?;Ok(text)}
        _=>Err(fail("Source Text expression must return a string")),
    }
}

#[cfg(test)]
mod typed_text_tests {
    use super::*;
    fn evaluate(source:&str, time:Time, frame:i64, authored:&str)->Result<String> {
        let doc=crate::editor::blank();
        evaluate_text_source(&doc.composition().layers[0],&Expression{version:2,enabled:true,source:source.into()},time,frame,authored)
    }
    #[test]
    fn typed_text_values_are_deterministic() {
        let t=Time::new(3,2).unwrap();
        assert_eq!(evaluate(r#"value + " · " + pad(frame, 4) + " @ " + format(time, 2)"#,t,36,"タイトル").unwrap(),"タイトル · 0036 @ 1.50");
        assert_eq!(evaluate(r#""你好" + "\n" + format(2 + 3 * 4, 0)"#,t,36,"").unwrap(),"你好\n14");
        assert_eq!(evaluate(r#"pad(-7, 4)"#,t,0,"").unwrap(),"-007");
        assert_eq!(evaluate(r#"format(opacity * 100, 0)"#,t,0,"").unwrap(),"100");
    }
    #[test]
    fn text_and_scalar_dialects_remain_distinct_and_bounded() {
        assert!(validate_source(r#""text""#).is_err());
        assert!(validate_source("frame").is_err());
        assert!(validate_text_source("value").is_ok());
        for bad in ["42","frame","value + 10","format(value,2)","loop(2)","readFile()",r#"value * "x""#] {
            assert!(validate_text_source(bad).is_err(),"accepted {bad}");
        }
        let t=Time::new(0,1).unwrap();
        for bad in ["format(1/0,1)","format(1,10)","pad(1.5,4)",r#""\u0000""#]{
            assert!(evaluate(bad,t,0,"").is_err(),"accepted {bad}");
        }
        assert!(evaluate("value + value",t,0,&"a".repeat(9000)).is_err());
        let doc=crate::editor::blank();
        let mut layer=doc.composition().layers[0].clone();
        layer.expressions.insert("sourceText".into(),Expression{version:2,enabled:true,source:r#"format(rotation,0)"#.into()});
        assert!(validate(&layer).is_ok());
        layer.expressions.get_mut("sourceText").unwrap().version=1;
        assert!(validate(&layer).is_err());
    }
}
