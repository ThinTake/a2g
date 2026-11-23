use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use ts_rs::TS;

use crate::error::UriParseError;

/// Namespace segment of an `a2g://` URI. Strictly one of the four spec values.
/// `*` is only valid in subscription *patterns*, never in a concrete address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum A2gNamespace {
    #[serde(rename = "tools")]
    Tools,
    #[serde(rename = "states")]
    States,
    #[serde(rename = "events")]
    Events,
    #[serde(rename = "window")]
    Window,
}

impl FromStr for A2gNamespace {
    type Err = UriParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "tools" => Ok(Self::Tools),
            "states" => Ok(Self::States),
            "events" => Ok(Self::Events),
            "window" => Ok(Self::Window),
            other => Err(UriParseError::BadNamespace(other.to_string())),
        }
    }
}

impl fmt::Display for A2gNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Tools => "tools",
            Self::States => "states",
            Self::Events => "events",
            Self::Window => "window",
        };
        write!(f, "{s}")
    }
}

/// A parsed concrete `a2g://<app_id>/<instance_id>/<namespace>/<identifier>` URI.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct A2gUri {
    pub app_id: String,
    pub instance_id: String,
    pub namespace: A2gNamespace,
    /// Dot-separated hierarchical path, e.g. `timeline.split_clip`.
    pub identifier: String,
}

impl A2gUri {
    pub fn new(
        app_id: impl Into<String>,
        instance_id: impl Into<String>,
        namespace: A2gNamespace,
        identifier: impl Into<String>,
    ) -> Result<Self, UriParseError> {
        let uri = Self {
            app_id: app_id.into(),
            instance_id: instance_id.into(),
            namespace,
            identifier: identifier.into(),
        };
        uri.validate()?;
        Ok(uri)
    }

    fn validate(&self) -> Result<(), UriParseError> {
        if self.app_id.is_empty() || self.app_id.contains('/') {
            return Err(UriParseError::BadSegment(format!(
                "app_id {:?}",
                self.app_id
            )));
        }
        if self.instance_id.is_empty() || self.instance_id.contains('/') {
            return Err(UriParseError::BadSegment(format!(
                "instance_id {:?}",
                self.instance_id
            )));
        }
        if self.identifier.is_empty() {
            return Err(UriParseError::EmptyIdentifier);
        }
        if self.identifier.contains('/') {
            return Err(UriParseError::BadSegment(format!(
                "identifier {:?} must not contain '/'",
                self.identifier
            )));
        }
        Ok(())
    }

    /// `true` when the instance segment is the reserved `@focused` alias.
    pub fn is_focused_alias(&self) -> bool {
        self.instance_id == "@focused"
    }

    /// `a2g://<app>/<instance>` — the canonical instance key used for
    /// FIFO serialization, LIFO undo stacks, and the app registry.
    pub fn canonical_instance_uri(&self) -> String {
        format!("a2g://{}/{}", self.app_id, self.instance_id)
    }

    /// Split off the canonical instance URI from a full instance string.
    pub fn canonical_instance_of(app_id: &str, instance_id: &str) -> String {
        format!("a2g://{app_id}/{instance_id}")
    }

    /// Returns `true` if this concrete URI matches a subscription pattern.
    ///
    /// Pattern form is also `a2g://...` but segments may be `*`:
    /// - `app_id` / `instance_id` / `namespace`: exact match or `*`.
    /// - `identifier`: `*` matches any char sequence (including `.`),
    ///   so `render.*` matches `render.failed`. `**` is accepted as an
    ///   alias for `*` (e.g. `a2g://*/*/events/**` from the CLI docs).
    pub fn matches_pattern(&self, pattern: &str) -> bool {
        let pat = match A2gPattern::parse(pattern) {
            Ok(p) => p,
            Err(_) => return false,
        };
        pat.matches(self)
    }
}

impl FromStr for A2gUri {
    type Err = UriParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let rest = s
            .strip_prefix("a2g://")
            .ok_or_else(|| UriParseError::BadScheme(s.to_string()))?;
        let mut parts = rest.splitn(4, '/');
        let app_id = parts.next().unwrap_or("").to_string();
        let instance_id = parts.next().unwrap_or("").to_string();
        let namespace_s = parts.next().unwrap_or("");
        let identifier = parts.next().unwrap_or("").to_string();
        if app_id.is_empty() {
            return Err(UriParseError::BadSegment("empty app_id".into()));
        }
        if instance_id.is_empty() {
            return Err(UriParseError::BadSegment("empty instance_id".into()));
        }
        if namespace_s.is_empty() {
            return Err(UriParseError::BadSegment("empty namespace".into()));
        }
        let namespace = namespace_s.parse::<A2gNamespace>()?;
        let uri = Self {
            app_id,
            instance_id,
            namespace,
            identifier,
        };
        uri.validate()?;
        Ok(uri)
    }
}

impl fmt::Display for A2gUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a2g://{}/{}/{}/{}",
            self.app_id, self.instance_id, self.namespace, self.identifier
        )
    }
}

/// A parsed subscription pattern (segments may contain `*`).
#[derive(Debug, Clone)]
pub struct A2gPattern {
    pub app: String,
    pub instance: String,
    pub namespace: String,
    pub identifier: String,
}

impl A2gPattern {
    pub fn parse(pattern: &str) -> Result<Self, UriParseError> {
        let rest = pattern
            .strip_prefix("a2g://")
            .ok_or_else(|| UriParseError::BadScheme(pattern.to_string()))?;
        let mut parts = rest.splitn(4, '/');
        Ok(Self {
            app: parts.next().unwrap_or("").to_string(),
            instance: parts.next().unwrap_or("").to_string(),
            namespace: parts.next().unwrap_or("").to_string(),
            identifier: parts.next().unwrap_or("").to_string(),
        })
    }

    pub fn matches(&self, uri: &A2gUri) -> bool {
        if self.app != "*" && self.app != uri.app_id {
            return false;
        }
        if self.instance != "*" && self.instance != uri.instance_id {
            // `@focused` never appears in topics; a `*` pattern matches all.
            return false;
        }
        if self.namespace != "*" && self.namespace != uri.namespace.to_string() {
            return false;
        }
        wildcard_match(&self.identifier, &uri.identifier)
    }
}

/// `*` matches any char sequence (including `.` and empty).
/// Used for identifier patterns like `render.*`.
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    if pattern == "*" || pattern == "**" {
        return true;
    }
    if !pattern.contains('*') {
        return pattern == value;
    }
    // Iterative glob without recursion: split on '*' and match in order.
    let mut v = value;
    let mut parts = pattern.split('*').peekable();
    let first = parts.next().unwrap_or("");
    // Leading literal must be a prefix (unless pattern starts with '*').
    if !pattern.starts_with('*') {
        if !v.starts_with(first) {
            return false;
        }
        v = &v[first.len()..];
    } else if !first.is_empty() {
        // unreachable: starts_with('*') implies first == ""
    }
    let remaining: Vec<&str> = parts.collect();
    for (i, part) in remaining.iter().enumerate() {
        let last = i == remaining.len() - 1;
        if part.is_empty() {
            continue;
        }
        if last && !pattern.ends_with('*') {
            // Trailing literal must be a suffix, and occur after consumed prefix.
            return v.ends_with(part);
        }
        match v.find(part) {
            Some(idx) => v = &v[idx + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    #[test]
    fn sanity_wildcard() {
        assert!(wildcard_match("render.*", "render.failed"));
        assert!(!wildcard_match("render.*", "timeline.seek"));
        assert!(wildcard_match("*", "anything.at.all"));
        assert!(wildcard_match("**", "anything.at.all"));
        assert!(wildcard_match("a*b", "axxb"));
        assert!(!wildcard_match("a*b", "axxc"));
    }
}
