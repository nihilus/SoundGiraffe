//! Offline Audacity chain XML execution and a bounded Nyquist subset.
//!
//! [`execute_chain`] runs Audacity `<chain>` effects over interleaved `f32`
//! samples. Known Audacity effects map to [`crate::audio_edit`] operations and
//! every other name is mapped through [`crate::compat::map_effect_to_preset`]
//! to a [`crate::fx::FxConfig`] preset. [`execute_nyquist`] evaluates a small,
//! bounded Nyquist s-expression subset (`;control` declarations plus `mult`,
//! `sum`, `prod`, `scale`, `clip`, `s-rest`, `osc`, `setf`/`setq`) into a mono
//! sample buffer.

use crate::audio_edit::{EditOp, apply_edit};
use crate::compat::{AudacityChain, map_effect_to_preset};
use crate::effect_hosts::process_fx_config;
use crate::fx::FxConfig;
use std::collections::BTreeMap;

const MAX_CHAIN_XML_BYTES: usize = 1024 * 1024;
const MAX_CHAIN_EFFECTS: usize = 1024;
const MAX_NYQUIST_SCRIPT_BYTES: usize = 256 * 1024;
const MAX_NYQUIST_SAMPLES: usize = 32_000_000;
const MAX_NYQUIST_DURATION_MS: u32 = 600_000;
const MAX_NYQUIST_RATE: u32 = 192_000;
const MAX_NYQUIST_DEPTH: usize = 64;
const MAX_NYQUIST_NODES: usize = 200_000;
const MAX_NYQUIST_CONTROLS: usize = 64;
const MAX_CONTROL_LENGTH: usize = 512;

fn validate_audio(samples: &[f32], channels: u16, sample_rate: u32) -> Result<(), String> {
    if channels == 0 {
        return Err("audio channels must be greater than zero".to_string());
    }
    if sample_rate == 0 {
        return Err("audio sample rate must be greater than zero".to_string());
    }
    if samples.len() % channels as usize != 0 {
        return Err(format!(
            "sample count {} is not a multiple of {channels} channels",
            samples.len()
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
struct ChainParam {
    name: String,
    value: String,
}

#[derive(Clone, Debug, PartialEq)]
struct ChainStep {
    name: String,
    params: Vec<ChainParam>,
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some(end) = rest.find(';') {
            let entity = &rest[..=end];
            let replacement = match entity {
                "&amp;" => Some("&"),
                "&lt;" => Some("<"),
                "&gt;" => Some(">"),
                "&quot;" => Some("\""),
                "&apos;" => Some("'"),
                _ => None,
            };
            if let Some(value) = replacement {
                out.push_str(value);
                rest = &rest[end + 1..];
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (offset, ch) in xml[start..].char_indices() {
        match quote {
            Some(active) if ch == active => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '>' => return Some(start + offset),
            None => {}
        }
    }
    None
}

fn find_attr(tag: &str, wanted: &str) -> Option<String> {
    let wanted_lower = wanted.to_ascii_lowercase();
    let mut rest = tag;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let index = lower.find(&wanted_lower)?;
        let before = &rest[..index];
        let before_ok = before
            .chars()
            .next_back()
            .is_none_or(|ch| ch.is_whitespace() || ch == '/');
        let after_index = index + wanted_lower.len();
        let after = &rest[after_index..];
        if !before_ok {
            rest = after;
            continue;
        }
        let trimmed = after.trim_start();
        let Some(value_start) = trimmed.strip_prefix('=') else {
            rest = after;
            continue;
        };
        let value_start = value_start.trim_start();
        let Some(quote) = value_start.chars().next() else {
            return None;
        };
        if quote != '"' && quote != '\'' {
            return None;
        }
        let inner = &value_start[quote.len_utf8()..];
        let end = inner.find(quote)?;
        return Some(inner[..end].to_string());
    }
    None
}

fn parse_params(content: &str) -> Vec<ChainParam> {
    let mut params = Vec::new();
    let mut pos = 0usize;
    while let Some(relative) = content[pos..].find("<param") {
        let start = pos + relative;
        let after = start + "<param".len();
        let bytes = content.as_bytes();
        if !bytes
            .get(after)
            .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'/' || *byte == b'>')
        {
            pos = after;
            continue;
        }
        let Some(tag_end) = find_tag_end(content, after) else {
            break;
        };
        let tag = &content[after..tag_end];
        pos = tag_end + 1;
        if let (Some(name), Some(value)) = (find_attr(tag, "name"), find_attr(tag, "value")) {
            params.push(ChainParam {
                name: decode_entities(&name),
                value: decode_entities(&value),
            });
        }
        if params.len() > MAX_CHAIN_EFFECTS {
            break;
        }
    }
    params
}

fn parse_chain_steps(xml: &str) -> Vec<ChainStep> {
    let mut steps = Vec::new();
    let bytes = xml.as_bytes();
    let mut pos = 0usize;
    while let Some(relative) = xml[pos..].find("<effect") {
        let start = pos + relative;
        let after = start + "<effect".len();
        if !bytes
            .get(after)
            .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'/' || *byte == b'>')
        {
            pos = after;
            continue;
        }
        let Some(tag_end) = find_tag_end(xml, after) else {
            break;
        };
        let tag = &xml[after..tag_end];
        let self_closing = tag.trim_end().ends_with('/');
        let mut content = String::new();
        if self_closing {
            pos = tag_end + 1;
        } else if let Some(relative_end) = xml[tag_end + 1..].find("</effect>") {
            let content_start = tag_end + 1;
            let content_end = content_start + relative_end;
            content = xml[content_start..content_end].to_string();
            pos = content_end + "</effect>".len();
        } else {
            content = xml[tag_end + 1..].to_string();
            pos = xml.len();
        }
        let params = parse_params(&content);
        let name = find_attr(tag, "name")
            .map(|value| decode_entities(&value))
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| decode_entities(content.trim()));
        let name = name.trim().to_string();
        if !name.is_empty() {
            steps.push(ChainStep { name, params });
        }
        if steps.len() > MAX_CHAIN_EFFECTS {
            break;
        }
    }
    steps
}

fn param_number(params: &[ChainParam], keys: &[&str]) -> Option<f32> {
    for param in params {
        let lower = param.name.to_ascii_lowercase();
        if !keys.iter().any(|key| lower.contains(key)) {
            continue;
        }
        if let Ok(value) = param.value.trim().parse::<f32>()
            && value.is_finite()
        {
            return Some(value);
        }
    }
    None
}

fn param_ms(params: &[ChainParam], keys: &[&str]) -> Option<u32> {
    for param in params {
        let lower = param.name.to_ascii_lowercase();
        if !keys.iter().any(|key| lower.contains(key)) {
            continue;
        }
        if let Ok(value) = param.value.trim().parse::<f32>()
            && value.is_finite()
        {
            let ms = if lower.contains("sec") && !lower.contains("ms") {
                value * 1000.0
            } else {
                value
            };
            return Some(ms.round().clamp(0.0, u32::MAX as f32) as u32);
        }
    }
    None
}

enum ChainAction {
    Edit(EditOp),
    Preset(String),
}

fn plan_chain_step(step: &ChainStep, duration_ms: u64) -> Result<ChainAction, String> {
    let lower = step.name.trim().to_ascii_lowercase();
    let key = lower.rsplit(':').next().unwrap_or(&lower).trim();
    match key {
        "amplify" | "gain" | "amplify..." => {
            let db = param_number(&step.params, &["amplification", "gain", "db"]).unwrap_or(0.0);
            Ok(ChainAction::Edit(EditOp::Gain { db }))
        }
        "normalize" | "normalise" => {
            let target_dbfs = param_number(
                &step.params,
                &["peak level", "peak", "target", "level", "db", "normalize"],
            )
            .unwrap_or(-1.0);
            if !target_dbfs.is_finite() {
                return Err(format!(
                    "effect '{}': normalize target must be finite",
                    step.name
                ));
            }
            Ok(ChainAction::Edit(EditOp::Normalize { target_dbfs }))
        }
        "fade in" | "fadein" | "fade-in" => {
            let ms = param_ms(
                &step.params,
                &["duration", "length", "time", "second", "ms"],
            )
            .unwrap_or(1_000);
            Ok(ChainAction::Edit(EditOp::FadeIn { ms }))
        }
        "fade out" | "fadeout" | "fade-out" => {
            let ms = param_ms(
                &step.params,
                &["duration", "length", "time", "second", "ms"],
            )
            .unwrap_or(1_000);
            Ok(ChainAction::Edit(EditOp::FadeOut { ms }))
        }
        "reverse" => Ok(ChainAction::Edit(EditOp::Reverse)),
        "trim" | "trim audio" => {
            let start_ms = param_ms(&step.params, &["start", "from", "begin"]).unwrap_or(0) as u64;
            let end_ms = u64::from(
                param_ms(&step.params, &["end", "to", "finish"])
                    .unwrap_or_else(|| duration_ms.min(u64::from(u32::MAX)) as u32),
            );
            Ok(ChainAction::Edit(EditOp::Trim { start_ms, end_ms }))
        }
        "silence" | "silence audio" => {
            let start_ms = param_ms(&step.params, &["start", "from", "begin"]).unwrap_or(0) as u64;
            let end_ms = u64::from(
                param_ms(&step.params, &["end", "to", "finish"])
                    .unwrap_or_else(|| duration_ms.min(u64::from(u32::MAX)) as u32),
            );
            Ok(ChainAction::Edit(EditOp::Silence { start_ms, end_ms }))
        }
        _ => match map_effect_to_preset(&step.name) {
            Some(preset) => Ok(ChainAction::Preset(preset.to_string())),
            None => Err(format!("unsupported Audacity chain effect '{}'", step.name)),
        },
    }
}

/// Executes an Audacity chain XML description against interleaved `samples`.
///
/// Effects are planned and validated before any sample is modified, so an
/// unsupported effect leaves `samples` untouched. Returns the applied effect
/// names in chain order.
pub fn execute_chain(
    samples: &mut [f32],
    channels: u16,
    sample_rate: u32,
    chain_xml: &str,
) -> Result<Vec<String>, String> {
    validate_audio(samples, channels, sample_rate)?;
    if chain_xml.len() > MAX_CHAIN_XML_BYTES {
        return Err(format!(
            "Audacity chain XML exceeds {MAX_CHAIN_XML_BYTES} byte limit"
        ));
    }
    let parsed = AudacityChain::parse(chain_xml);
    let mut steps = parse_chain_steps(chain_xml);
    if steps.len() != parsed.effects.len()
        || !steps
            .iter()
            .zip(&parsed.effects)
            .all(|(step, name)| step.name == *name)
    {
        steps = parsed
            .effects
            .into_iter()
            .map(|name| ChainStep {
                name,
                params: Vec::new(),
            })
            .collect();
    }
    if steps.len() > MAX_CHAIN_EFFECTS {
        return Err(format!(
            "Audacity chain has {} effects, limit {MAX_CHAIN_EFFECTS}",
            steps.len()
        ));
    }
    if steps.is_empty() {
        return Ok(Vec::new());
    }
    let frames = samples.len() / channels as usize;
    let duration_ms = (frames as u64).saturating_mul(1000) / u64::from(sample_rate);
    let mut actions = Vec::with_capacity(steps.len());
    for step in &steps {
        actions.push(plan_chain_step(step, duration_ms)?);
    }

    let mut working = samples.to_vec();
    for (step, action) in steps.iter().zip(actions) {
        match action {
            ChainAction::Edit(op) => apply_edit(&mut working, channels, sample_rate, &op)
                .map_err(|error| format!("effect '{}': {error}", step.name))?,
            ChainAction::Preset(preset) => {
                let config = FxConfig::preset(&preset)
                    .ok_or_else(|| format!("effect '{}': unknown preset '{preset}'", step.name))?;
                process_fx_config(&mut working, channels, sample_rate, &config)
                    .map_err(|error| format!("effect '{}': {error}", step.name))?;
            }
        }
    }
    samples.copy_from_slice(&working);
    Ok(steps.into_iter().map(|step| step.name).collect())
}

#[derive(Clone, Debug, PartialEq)]
enum NyToken {
    LParen,
    RParen,
    Atom(String),
    Str(String),
}

fn tokenize_nyquist(script: &str) -> Result<Vec<NyToken>, String> {
    let chars: Vec<char> = script.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if ch == ';' {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        match ch {
            '(' => {
                tokens.push(NyToken::LParen);
                index += 1;
            }
            ')' => {
                tokens.push(NyToken::RParen);
                index += 1;
            }
            '"' => {
                index += 1;
                let mut text = String::new();
                let mut closed = false;
                while index < chars.len() {
                    let current = chars[index];
                    if current == '\\' {
                        index += 1;
                        if index < chars.len() {
                            text.push(chars[index]);
                            index += 1;
                        }
                        continue;
                    }
                    if current == '"' {
                        index += 1;
                        closed = true;
                        break;
                    }
                    text.push(current);
                    index += 1;
                }
                if !closed {
                    return Err("unterminated string in Nyquist script".to_string());
                }
                tokens.push(NyToken::Str(text));
            }
            _ => {
                let mut atom = String::new();
                while index < chars.len() {
                    let current = chars[index];
                    if current.is_whitespace()
                        || current == '('
                        || current == ')'
                        || current == ';'
                        || current == '"'
                    {
                        break;
                    }
                    atom.push(current);
                    index += 1;
                }
                tokens.push(NyToken::Atom(atom));
            }
        }
        if tokens.len() > MAX_NYQUIST_NODES {
            return Err(format!(
                "Nyquist token count exceeds limit {MAX_NYQUIST_NODES}"
            ));
        }
    }
    Ok(tokens)
}

#[derive(Clone, Debug, PartialEq)]
enum SExpr {
    Atom(String),
    Str(String),
    List(Vec<SExpr>),
}

struct NyParser {
    tokens: Vec<NyToken>,
    pos: usize,
    nodes: usize,
}

impl NyParser {
    fn parse_all(&mut self) -> Result<Vec<SExpr>, String> {
        let mut forms = Vec::new();
        while self.pos < self.tokens.len() {
            forms.push(self.parse_expr(0)?);
            if forms.len() > MAX_NYQUIST_NODES {
                return Err(format!(
                    "Nyquist expression count exceeds limit {MAX_NYQUIST_NODES}"
                ));
            }
        }
        Ok(forms)
    }

    fn parse_expr(&mut self, depth: usize) -> Result<SExpr, String> {
        if depth > MAX_NYQUIST_DEPTH {
            return Err(format!(
                "Nyquist expression nesting exceeds limit {MAX_NYQUIST_DEPTH}"
            ));
        }
        if self.nodes >= MAX_NYQUIST_NODES {
            return Err(format!(
                "Nyquist expression size exceeds limit {MAX_NYQUIST_NODES}"
            ));
        }
        self.nodes += 1;
        let token = self
            .tokens
            .get(self.pos)
            .cloned()
            .ok_or_else(|| "unexpected end of Nyquist script".to_string())?;
        self.pos += 1;
        match token {
            NyToken::LParen => {
                let mut items = Vec::new();
                loop {
                    match self.tokens.get(self.pos) {
                        None => return Err("unclosed '(' in Nyquist script".to_string()),
                        Some(NyToken::RParen) => {
                            self.pos += 1;
                            break;
                        }
                        Some(_) => items.push(self.parse_expr(depth + 1)?),
                    }
                }
                Ok(SExpr::List(items))
            }
            NyToken::RParen => Err("unexpected ')' in Nyquist script".to_string()),
            NyToken::Atom(atom) => Ok(SExpr::Atom(atom)),
            NyToken::Str(text) => Ok(SExpr::Str(text)),
        }
    }
}

fn split_control_tokens(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_content = false;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_content = true;
            }
            '\\' if in_quotes => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
                has_content = true;
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if has_content || !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                    has_content = false;
                }
            }
            ch => {
                current.push(ch);
                has_content = true;
            }
        }
    }
    if in_quotes {
        return Err("unterminated quote in ;control declaration".to_string());
    }
    if has_content || !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn parse_nyquist_controls(
    script: &str,
    controls: &BTreeMap<String, f32>,
) -> Result<BTreeMap<String, f64>, String> {
    let mut env = BTreeMap::new();
    let mut declared = 0usize;
    for line in script.lines() {
        let trimmed = line.trim_start();
        if trimmed.len() > MAX_CONTROL_LENGTH {
            return Err(format!(
                "Nyquist header line exceeds {MAX_CONTROL_LENGTH} characters"
            ));
        }
        let Some(rest) = trimmed.strip_prefix(';') else {
            continue;
        };
        let rest = rest.trim_start();
        let lower = rest.to_ascii_lowercase();
        if !(lower.starts_with("control")
            && lower[7..].starts_with(|ch: char| ch.is_whitespace() || ch == ':'))
        {
            continue;
        }
        let body = rest[7..].trim_start().trim_start_matches(':').trim();
        let tokens = split_control_tokens(body)?;
        if tokens.len() < 4 {
            return Err(format!("invalid ;control declaration: {}", line.trim()));
        }
        let name = tokens[0].clone();
        let default = tokens[3].parse::<f64>().map_err(|_| {
            format!(
                "invalid ;control default '{}' for control '{name}'",
                tokens[3]
            )
        })?;
        if !default.is_finite() {
            return Err(format!(";control default for '{name}' must be finite"));
        }
        declared += 1;
        if declared > MAX_NYQUIST_CONTROLS {
            return Err(format!(
                "Nyquist ;control count exceeds limit {MAX_NYQUIST_CONTROLS}"
            ));
        }
        env.insert(name, default);
    }
    for (name, value) in controls {
        if !value.is_finite() {
            return Err(format!("Nyquist control '{name}' value must be finite"));
        }
        env.insert(name.clone(), f64::from(*value));
    }
    Ok(env)
}

#[derive(Clone, Debug)]
enum Value {
    Scalar(f64),
    Buffer(Vec<f32>),
}

impl Value {
    fn scalar(&self, context: &str) -> Result<f64, String> {
        match self {
            Self::Scalar(value) => Ok(*value),
            Self::Buffer(_) => Err(format!("{context} expects a scalar value, got audio")),
        }
    }
}

struct NyEvaluator {
    rate: f64,
    frames: usize,
    budget: usize,
    depth: usize,
    env: BTreeMap<String, f64>,
}

impl NyEvaluator {
    fn eval(&mut self, expr: &SExpr) -> Result<Value, String> {
        if self.depth >= MAX_NYQUIST_DEPTH {
            return Err(format!(
                "Nyquist evaluation depth exceeds limit {MAX_NYQUIST_DEPTH}"
            ));
        }
        if self.budget == 0 {
            return Err(format!(
                "Nyquist evaluation operations exceed limit {MAX_NYQUIST_NODES}"
            ));
        }
        self.budget -= 1;
        match expr {
            SExpr::Atom(atom) => self.atom_value(atom),
            SExpr::Str(text) => Err(format!(
                "unexpected string literal \"{text}\" in Nyquist expression"
            )),
            SExpr::List(items) => {
                let Some(SExpr::Atom(head)) = items.first() else {
                    return Err("Nyquist function name must be a symbol".to_string());
                };
                let head = head.to_ascii_lowercase();
                let args = &items[1..];
                self.depth += 1;
                let result = self.eval_call(&head, args);
                self.depth -= 1;
                result
            }
        }
    }

    fn atom_value(&self, atom: &str) -> Result<Value, String> {
        if let Some(value) = self.env.get(atom) {
            return Ok(Value::Scalar(*value));
        }
        match atom.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Value::Scalar(value)),
            Ok(_) => Err(format!("Nyquist number '{atom}' is not finite")),
            Err(_) => Err(format!("unknown Nyquist symbol '{atom}'")),
        }
    }

    fn eval_args(&mut self, args: &[SExpr]) -> Result<Vec<Value>, String> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval(arg)?);
        }
        Ok(values)
    }

    fn eval_call(&mut self, head: &str, args: &[SExpr]) -> Result<Value, String> {
        match head {
            "setf" | "setq" => {
                if args.len() != 2 {
                    return Err(format!("{head} expects a symbol and a value"));
                }
                let name = match &args[0] {
                    SExpr::Atom(name) => name.clone(),
                    _ => return Err(format!("{head} first argument must be a symbol")),
                };
                let value = self.eval(&args[1])?;
                let scalar = value.scalar(head)?;
                self.env.insert(name, scalar);
                Ok(Value::Scalar(scalar))
            }
            "mult" | "prod" => {
                if args.is_empty() {
                    return Err(format!("{head} expects at least one argument"));
                }
                let values = self.eval_args(args)?;
                combine_mult(values)
            }
            "sum" => {
                if args.is_empty() {
                    return Err("sum expects at least one argument".to_string());
                }
                let values = self.eval_args(args)?;
                combine_sum(values)
            }
            "scale" => {
                if args.len() != 2 {
                    return Err("scale expects two arguments".to_string());
                }
                let mut values = self.eval_args(args)?.into_iter();
                let first = values.next().unwrap();
                let second = values.next().unwrap();
                match (first, second) {
                    (Value::Scalar(a), Value::Scalar(b)) => Ok(Value::Scalar(a * b)),
                    (Value::Buffer(samples), Value::Scalar(factor))
                    | (Value::Scalar(factor), Value::Buffer(samples)) => {
                        if !factor.is_finite() {
                            return Err("scale factor must be finite".to_string());
                        }
                        Ok(Value::Buffer(scale_buffer(samples, factor)))
                    }
                    (Value::Buffer(_), Value::Buffer(_)) => {
                        Err("scale expects one audio buffer and one scalar".to_string())
                    }
                }
            }
            "clip" => {
                if args.is_empty() || args.len() > 3 {
                    return Err("clip expects one to three arguments".to_string());
                }
                let mut values = self.eval_args(args)?.into_iter();
                let target = values.next().unwrap();
                let (low, high) = match values.len() {
                    0 => (-1.0, 1.0),
                    1 => {
                        let peak = values.next().unwrap().scalar("clip")?;
                        if !peak.is_finite() || peak < 0.0 {
                            return Err(
                                "clip peak must be a finite non-negative number".to_string()
                            );
                        }
                        (-peak, peak)
                    }
                    2 => {
                        let low = values.next().unwrap().scalar("clip")?;
                        let high = values.next().unwrap().scalar("clip")?;
                        if !low.is_finite() || !high.is_finite() || low > high {
                            return Err("clip bounds must be finite with low <= high".to_string());
                        }
                        (low, high)
                    }
                    _ => unreachable!("argument count checked"),
                };
                Ok(clip_value(target, low, high))
            }
            "s-rest" => {
                if args.len() > 1 {
                    return Err("s-rest expects zero or one argument".to_string());
                }
                let frames = if let Some(arg) = args.first() {
                    let seconds = self.eval(arg)?.scalar("s-rest duration")?;
                    if !seconds.is_finite() || seconds < 0.0 {
                        return Err(
                            "s-rest duration must be a finite non-negative number".to_string()
                        );
                    }
                    let frames = (seconds * self.rate).round();
                    if !frames.is_finite() || frames > self.frames as f64 {
                        return Err(format!(
                            "s-rest duration exceeds the bounded render length ({:.3} s)",
                            self.frames as f64 / self.rate
                        ));
                    }
                    frames as usize
                } else {
                    self.frames
                };
                Ok(Value::Buffer(vec![0.0; frames]))
            }
            "osc" => {
                if args.is_empty() || args.len() > 2 {
                    return Err("osc expects a frequency and optional phase".to_string());
                }
                let values = self.eval_args(args)?;
                let frequency = values[0].scalar("osc frequency")?;
                if !frequency.is_finite() || frequency.abs() > 1_000_000.0 {
                    return Err("osc frequency must be finite and at most 1 MHz".to_string());
                }
                let phase = match values.get(1) {
                    Some(value) => value.scalar("osc phase")?,
                    None => 0.0,
                };
                if !phase.is_finite() {
                    return Err("osc phase must be finite".to_string());
                }
                let step = std::f64::consts::TAU * frequency / self.rate;
                let mut current_phase = phase.rem_euclid(std::f64::consts::TAU);
                let mut samples = Vec::with_capacity(self.frames);
                for _ in 0..self.frames {
                    let value = current_phase.sin() as f32;
                    samples.push(if value.is_finite() { value } else { 0.0 });
                    current_phase += step;
                    if current_phase >= std::f64::consts::TAU || current_phase < 0.0 {
                        current_phase = current_phase.rem_euclid(std::f64::consts::TAU);
                    }
                }
                Ok(Value::Buffer(samples))
            }
            "abs" | "neg" | "db-to-linear" | "linear-to-db" => {
                if args.len() != 1 {
                    return Err(format!("{head} expects one argument"));
                }
                let value = self.eval(&args[0])?;
                Ok(map_value(value, |x| match head {
                    "abs" => x.abs(),
                    "neg" => -x,
                    "db-to-linear" => 10f64.powf(x / 20.0),
                    "linear-to-db" => 20.0 * x.abs().max(1e-12).log10(),
                    _ => unreachable!("unary op matched above"),
                }))
            }
            other => Err(format!("unsupported Nyquist function '{other}'")),
        }
    }
}

fn scale_buffer(mut samples: Vec<f32>, factor: f64) -> Vec<f32> {
    for sample in &mut samples {
        let value = f64::from(*sample) * factor;
        *sample = if value.is_finite() { value as f32 } else { 0.0 };
    }
    samples
}

fn combine_mult(values: Vec<Value>) -> Result<Value, String> {
    let mut iter = values.into_iter();
    let mut acc = iter.next().unwrap();
    for value in iter {
        acc = match (acc, value) {
            (Value::Scalar(a), Value::Scalar(b)) => Value::Scalar(a * b),
            (Value::Buffer(samples), Value::Scalar(factor))
            | (Value::Scalar(factor), Value::Buffer(samples)) => {
                if !factor.is_finite() {
                    return Err("mult scalar factor must be finite".to_string());
                }
                Value::Buffer(scale_buffer(samples, factor))
            }
            (Value::Buffer(mut a), Value::Buffer(b)) => {
                let len = a.len().min(b.len());
                a.truncate(len);
                for (x, y) in a.iter_mut().zip(&b) {
                    let value = f64::from(*x) * f64::from(*y);
                    *x = if value.is_finite() { value as f32 } else { 0.0 };
                }
                Value::Buffer(a)
            }
        };
    }
    if let Value::Scalar(value) = acc
        && !value.is_finite()
    {
        return Err("mult result is not finite".to_string());
    }
    Ok(acc)
}

fn combine_sum(values: Vec<Value>) -> Result<Value, String> {
    let mut iter = values.into_iter();
    let mut acc = iter.next().unwrap();
    for value in iter {
        acc = match (acc, value) {
            (Value::Scalar(a), Value::Scalar(b)) => Value::Scalar(a + b),
            (Value::Buffer(mut samples), Value::Scalar(offset))
            | (Value::Scalar(offset), Value::Buffer(mut samples)) => {
                if !offset.is_finite() {
                    return Err("sum offset must be finite".to_string());
                }
                for sample in &mut samples {
                    let value = f64::from(*sample) + offset;
                    *sample = if value.is_finite() { value as f32 } else { 0.0 };
                }
                Value::Buffer(samples)
            }
            (Value::Buffer(mut a), Value::Buffer(b)) => {
                let len = a.len().min(b.len());
                a.truncate(len);
                for (x, y) in a.iter_mut().zip(&b) {
                    let value = f64::from(*x) + f64::from(*y);
                    *x = if value.is_finite() { value as f32 } else { 0.0 };
                }
                Value::Buffer(a)
            }
        };
    }
    if let Value::Scalar(value) = acc
        && !value.is_finite()
    {
        return Err("sum result is not finite".to_string());
    }
    Ok(acc)
}

fn clip_value(value: Value, low: f64, high: f64) -> Value {
    let clip_scalar = |x: f64| {
        let clipped = x.clamp(low, high);
        if clipped.is_finite() { clipped } else { 0.0 }
    };
    match value {
        Value::Scalar(value) => Value::Scalar(clip_scalar(value)),
        Value::Buffer(samples) => Value::Buffer(
            samples
                .into_iter()
                .map(|sample| {
                    let value = f64::from(sample).clamp(low, high);
                    if value.is_finite() { value as f32 } else { 0.0 }
                })
                .collect(),
        ),
    }
}

fn map_value<F: Fn(f64) -> f64>(value: Value, op: F) -> Value {
    match value {
        Value::Scalar(x) => {
            let result = op(x);
            Value::Scalar(if result.is_finite() { result } else { 0.0 })
        }
        Value::Buffer(samples) => Value::Buffer(
            samples
                .into_iter()
                .map(|sample| {
                    let result = op(f64::from(sample));
                    if result.is_finite() {
                        result.clamp(-1.0, 1.0) as f32
                    } else {
                        0.0
                    }
                })
                .collect(),
        ),
    }
}

/// Evaluates a bounded Nyquist subset into mono `f32` samples.
///
/// Supports `;control name "label" real default min max` declarations
/// (overridden by `controls`), `setf`/`setq`, `(mult ...)`, `(prod ...)`,
/// `(sum ...)`, `(scale ...)`, `(clip ...)`, `(s-rest ...)`, `(osc freq
/// [phase])` and a few scalar helpers. Output is capped at 600 seconds,
/// 192 kHz, 32 million samples, 256 KiB of script and bounded AST depth/size;
/// samples are finite and clamped to `[-1.0, 1.0]`.
pub fn execute_nyquist(
    script: &str,
    duration_ms: u32,
    sample_rate: u32,
    controls: &BTreeMap<String, f32>,
) -> Result<Vec<f32>, String> {
    if script.len() > MAX_NYQUIST_SCRIPT_BYTES {
        return Err(format!(
            "Nyquist script exceeds {MAX_NYQUIST_SCRIPT_BYTES} byte limit"
        ));
    }
    if sample_rate == 0 || sample_rate > MAX_NYQUIST_RATE {
        return Err(format!(
            "invalid Nyquist sample rate {sample_rate}: expected 1..={MAX_NYQUIST_RATE}"
        ));
    }
    if duration_ms > MAX_NYQUIST_DURATION_MS {
        return Err(format!(
            "Nyquist duration {duration_ms} ms exceeds {MAX_NYQUIST_DURATION_MS} ms limit"
        ));
    }
    let frames_u128 = u128::from(duration_ms) * u128::from(sample_rate) / 1000;
    if frames_u128 > MAX_NYQUIST_SAMPLES as u128 {
        return Err(format!(
            "Nyquist render length exceeds {MAX_NYQUIST_SAMPLES} samples"
        ));
    }
    let frames = frames_u128 as usize;
    let tokens = tokenize_nyquist(script)?;
    let mut parser = NyParser {
        tokens,
        pos: 0,
        nodes: 0,
    };
    let forms = parser.parse_all()?;
    if forms.is_empty() {
        return Err("Nyquist script contains no expressions".to_string());
    }
    let env = parse_nyquist_controls(script, controls)?;
    let mut evaluator = NyEvaluator {
        rate: f64::from(sample_rate),
        frames,
        budget: MAX_NYQUIST_NODES,
        depth: 0,
        env,
    };
    let mut last = None;
    for form in &forms {
        last = Some(evaluator.eval(form)?);
    }
    match last {
        Some(Value::Buffer(mut samples)) => {
            for sample in &mut samples {
                *sample = if sample.is_finite() {
                    sample.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
            Ok(samples)
        }
        Some(Value::Scalar(_)) => {
            Err("Nyquist script evaluated to a scalar, expected an audio buffer".to_string())
        }
        None => Err("Nyquist script contains no expressions".to_string()),
    }
}
