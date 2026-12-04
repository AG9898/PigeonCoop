// Ingest-time redaction and capture policy (FOUND-903, DEC-017 §7, DEC-020).
//
// `Recorder::append_report` sanitizes every report through this module before
// validation, identity classification and persistence, so no caller can store
// unredacted content. Exports re-apply the same pass.
//
// Rules, applied to every string under `/body` and `/coverage`:
// - environment: values inside `env`/`environment` objects are always removed,
//   and literal values of sensitive process environment variables are removed
//   wherever they appear (`environment_value`);
// - path globs: in an object whose `path`/`file`/`file_path` matches a project
//   glob, every other string is removed (`path_glob`);
// - built-in secret/token patterns (`secret_pattern`) and project patterns
//   (`user_pattern`).
// Each removal adds a typed `RedactionGap` (JSON pointer, reason, rule id, removed
// byte count). Gaps never contain the removed text or the pattern.
//
// Transcript-tier content is stored only when the project enables full
// transcript capture; otherwise the activity payload is dropped and the
// `transcript` coverage is reported as `partial`.

use std::sync::OnceLock;

use glob::Pattern;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use event_model::report::{
    CaptureCapability, CoverageRecord, CoverageStatus, RedactionGap, RedactionReason, ReportBody,
    ReportEnvelope, SourceTier,
};

/// Settings key holding the project's `CapturePolicy`.
pub const CAPTURE_POLICY_SETTING: &str = "capture_policy";

/// Replacement text for removed content.
pub const REDACTED: &str = "[redacted]";

/// Reason stored on the `transcript` coverage record when capture is off.
pub const TRANSCRIPT_DISABLED_REASON: &str =
    "full transcript capture is disabled for this project; content not stored";

/// A named project rule. Only `id` is ever recorded in a gap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedRule {
    pub id: String,
    pub pattern: String,
}

/// Per-project capture policy, stored in the settings table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CapturePolicy {
    /// Store transcript-tier content. Off by default.
    pub full_transcript: bool,
    /// Prune runs whose newest record is older than this many days.
    /// `None` keeps everything (prune is then refused).
    pub retention_days: Option<u32>,
    /// Extra regular expressions (`user_pattern`).
    pub user_patterns: Vec<NamedRule>,
    /// Glob patterns for files whose content is never stored (`path_glob`).
    pub path_globs: Vec<NamedRule>,
}

#[derive(Debug, Error)]
pub enum PolicyError {
    #[error("rule `{0}`: invalid pattern")]
    InvalidPattern(String),
    #[error("rule id must not be empty")]
    EmptyRuleId,
}

struct BuiltinRule {
    id: &'static str,
    regex: Regex,
}

fn builtin_rules() -> &'static [BuiltinRule] {
    static RULES: OnceLock<Vec<BuiltinRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            (
                "builtin.private_key",
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
            ),
            ("builtin.github_token", r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{22,255})"),
            ("builtin.aws_access_key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
            ("builtin.sk_api_key", r"\bsk-(?:ant-|proj-)?[A-Za-z0-9_-]{20,}"),
            ("builtin.slack_token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}"),
            ("builtin.google_api_key", r"\bAIza[0-9A-Za-z_-]{35}"),
            ("builtin.jwt", r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"),
            ("builtin.bearer_token", r"(?i)\bbearer\s+[A-Za-z0-9._~+/-]{16,}=*"),
            ("builtin.url_credentials", r"[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@]+:[^\s/@]+@"),
            (
                "builtin.secret_assignment",
                r#"(?i)\b[A-Z0-9_]*(?:password|passwd|secret|token|api_key|apikey|access_key)[A-Z0-9_]*\s*[:=]\s*["']?[^\s"']{8,}"#,
            ),
        ]
        .into_iter()
        .map(|(id, re)| BuiltinRule { id, regex: Regex::new(re).expect("builtin redaction regex") })
        .collect()
    })
}

/// Environment variable names whose values are treated as secrets.
fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "ACCESS_KEY", "PRIVATE_KEY", "CREDENTIAL", "AUTH"]
        .iter()
        .any(|needle| upper.contains(needle))
}

/// Minimum length of an environment value matched literally (avoids removing
/// short, common values such as `1` or `true`).
const MIN_ENV_VALUE_LEN: usize = 8;

/// Values of sensitive variables in this process's environment.
pub fn sensitive_process_env() -> Vec<(String, String)> {
    std::env::vars()
        .filter(|(k, v)| is_sensitive_env_name(k) && v.len() >= MIN_ENV_VALUE_LEN)
        .collect()
}

const ENV_CONTAINER_KEYS: &[&str] = &["env", "environment", "env_vars", "environment_variables"];
const PATH_KEYS: &[&str] = &["path", "file", "file_path"];

/// Compiled redaction rules for one policy.
pub struct Redactor {
    user: Vec<(String, Regex)>,
    globs: Vec<(String, Pattern)>,
    env_values: Vec<(String, String)>,
}

impl Redactor {
    pub fn new(policy: &CapturePolicy, env_values: Vec<(String, String)>) -> Result<Self, PolicyError> {
        let mut user = Vec::new();
        for rule in &policy.user_patterns {
            if rule.id.trim().is_empty() {
                return Err(PolicyError::EmptyRuleId);
            }
            let re = Regex::new(&rule.pattern).map_err(|_| PolicyError::InvalidPattern(rule.id.clone()))?;
            user.push((rule.id.clone(), re));
        }
        let mut globs = Vec::new();
        for rule in &policy.path_globs {
            if rule.id.trim().is_empty() {
                return Err(PolicyError::EmptyRuleId);
            }
            let p = Pattern::new(&rule.pattern).map_err(|_| PolicyError::InvalidPattern(rule.id.clone()))?;
            globs.push((rule.id.clone(), p));
        }
        let mut env_values: Vec<_> =
            env_values.into_iter().filter(|(_, v)| v.len() >= MIN_ENV_VALUE_LEN).collect();
        // Longest first so a value containing another is removed whole.
        env_values.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        Ok(Self { user, globs, env_values })
    }

    /// Redact every string in `value`, which sits at JSON pointer `base`.
    pub fn redact_value(&self, value: &mut Value, base: &str, gaps: &mut Vec<RedactionGap>) {
        self.walk(value, base, false, gaps);
    }

    fn walk(&self, value: &mut Value, path: &str, in_env: bool, gaps: &mut Vec<RedactionGap>) {
        if in_env {
            // Environment container values are never stored, whatever their type.
            let removed = match &*value {
                Value::String(s) => s.len(),
                other => other.to_string().len(),
            };
            if !matches!(value, Value::String(s) if s == REDACTED) {
                *value = Value::String(REDACTED.to_owned());
                gaps.push(gap(path, RedactionReason::EnvironmentValue, "builtin.env_container", removed));
            }
            return;
        }
        match value {
            Value::String(s) => self.redact_text(s, path, gaps),
            Value::Array(items) => {
                for (i, item) in items.iter_mut().enumerate() {
                    self.walk(item, &format!("{path}/{i}"), false, gaps);
                }
            }
            Value::Object(map) => {
                let glob_hit = PATH_KEYS.iter().find_map(|k| {
                    let p = map.get(*k)?.as_str()?;
                    self.globs.iter().find(|(_, g)| g.matches(p)).map(|(id, _)| (*k, id.clone()))
                });
                for (key, child) in map.iter_mut() {
                    let child_path = format!("{path}/{}", escape_pointer(key));
                    if let Some((path_key, rule_id)) = &glob_hit {
                        if key != path_key {
                            strip_strings(child, &child_path, rule_id, gaps);
                            continue;
                        }
                    }
                    let is_env = ENV_CONTAINER_KEYS.contains(&key.as_str()) && child.is_object();
                    if is_env {
                        if let Value::Object(env) = child {
                            for (name, v) in env.iter_mut() {
                                self.walk(v, &format!("{child_path}/{}", escape_pointer(name)), true, gaps);
                            }
                        }
                    } else {
                        self.walk(child, &child_path, false, gaps);
                    }
                }
            }
            _ => {}
        }
    }

    fn redact_text(&self, text: &mut String, path: &str, gaps: &mut Vec<RedactionGap>) {
        for (name, secret) in &self.env_values {
            let n = text.matches(secret.as_str()).count();
            if n > 0 {
                *text = text.replace(secret.as_str(), REDACTED);
                gaps.push(gap(path, RedactionReason::EnvironmentValue, &format!("env.{name}"), n * secret.len()));
            }
        }
        for rule in builtin_rules() {
            replace_matches(text, &rule.regex, path, RedactionReason::SecretPattern, rule.id, gaps);
        }
        for (id, re) in &self.user {
            replace_matches(text, re, path, RedactionReason::UserPattern, id, gaps);
        }
    }

    /// Sanitize a report for persistence or export: enforce transcript capture
    /// policy, then redact `/body` and `/coverage`, appending typed gaps.
    pub fn sanitize_report(&self, policy: &CapturePolicy, report: &mut ReportEnvelope) {
        if report.source == SourceTier::Transcript && !policy.full_transcript {
            if let ReportBody::Activity { payload, .. } = &mut report.body {
                *payload = Value::Object(Default::default());
            }
            report.coverage.retain(|c| c.capability != CaptureCapability::Transcript);
            report.coverage.push(CoverageRecord {
                capability: CaptureCapability::Transcript,
                status: CoverageStatus::Partial,
                reason: Some(TRANSCRIPT_DISABLED_REASON.to_owned()),
            });
        }

        let mut gaps = Vec::new();
        // Round-trip through JSON so every string field is covered uniformly.
        if let Ok(mut body) = serde_json::to_value(&report.body) {
            self.redact_value(&mut body, "/body", &mut gaps);
            if let Ok(b) = serde_json::from_value(body) {
                report.body = b;
            }
        }
        for (i, c) in report.coverage.iter_mut().enumerate() {
            if let Some(reason) = &mut c.reason {
                self.redact_text(reason, &format!("/coverage/{i}/reason"), &mut gaps);
            }
        }
        report.redactions.extend(gaps);
    }
}

fn replace_matches(
    text: &mut String,
    re: &Regex,
    path: &str,
    reason: RedactionReason,
    rule_id: &str,
    gaps: &mut Vec<RedactionGap>,
) {
    let removed: usize = re.find_iter(text).map(|m| m.len()).sum();
    if removed > 0 {
        *text = re.replace_all(text, REDACTED).into_owned();
        gaps.push(gap(path, reason, rule_id, removed));
    }
}

/// Remove every string under `value` (path-glob matched file content).
fn strip_strings(value: &mut Value, path: &str, rule_id: &str, gaps: &mut Vec<RedactionGap>) {
    match value {
        Value::String(s) if s != REDACTED => {
            let removed = s.len();
            *s = REDACTED.to_owned();
            gaps.push(gap(path, RedactionReason::PathGlob, rule_id, removed));
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                strip_strings(item, &format!("{path}/{i}"), rule_id, gaps);
            }
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                strip_strings(v, &format!("{path}/{}", escape_pointer(k)), rule_id, gaps);
            }
        }
        _ => {}
    }
}

fn gap(path: &str, reason: RedactionReason, rule_id: &str, removed: usize) -> RedactionGap {
    RedactionGap {
        field_path: path.to_owned(),
        reason,
        rule_id: Some(rule_id.to_owned()),
        removed_bytes: Some(removed as u64),
    }
}

/// RFC 6901 reference-token escaping.
fn escape_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}
