use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    /// Default 6-field cron expression (sec min hour dom mon dow)
    pub default_cron: String,
    /// Timezone for cron expressions. "UTC" (default), "local", or an offset
    /// like "+08:00", "+0800", "-05:00".
    #[serde(default = "default_timezone")]
    pub timezone: String,
    pub plans: Vec<Plan>,
}

fn default_timezone() -> String {
    "UTC".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Plan {
    pub name: String,
    pub provider: Provider,
    /// Base URL of the API endpoint (no trailing path; provider-specific path appended)
    pub url: String,
    /// API key (block-scalar style recommended for readability)
    pub key: String,
    pub model: String,
    /// Optional per-plan cron override (falls back to config.default_cron)
    #[serde(default)]
    pub cron: Option<String>,
}

/// Parse a timezone string into a fixed offset.
/// Supported forms:
///   - "UTC"  -> +00:00
///   - "local" -> current system local offset
///   - "+08:00", "+0800", "+8" -> east offset
///   - "-05:00", "-0500", "-5" -> west offset
pub fn parse_timezone(s: &str) -> Result<chrono::FixedOffset> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("utc") {
        return Ok(chrono::FixedOffset::east_opt(0).unwrap());
    }
    if s.eq_ignore_ascii_case("local") {
        let local = chrono::Local::now();
        let offset = local.offset().local_minus_utc();
        return chrono::FixedOffset::east_opt(offset).context("invalid local timezone offset");
    }

    // Parse ISO 8601 offset: ±HH:MM, ±HHMM, or ±H
    let (sign, rest) = if let Some(stripped) = s.strip_prefix('+') {
        (1, stripped)
    } else if let Some(stripped) = s.strip_prefix('-') {
        (-1, stripped)
    } else {
        anyhow::bail!(
            "timezone must be 'UTC', 'local', or an offset like '+08:00'; got '{}'",
            s
        );
    };

    let parts: Vec<&str> = rest.split(':').collect();
    let (hours, minutes) = match parts.len() {
        1 => {
            // HH, H, or HHMM (no colon)
            let part = parts[0];
            if part.len() == 4 {
                let h = i32::from_str(&part[0..2])
                    .with_context(|| format!("parsing timezone hours from '{}'", s))?;
                let m = i32::from_str(&part[2..4])
                    .with_context(|| format!("parsing timezone minutes from '{}'", s))?;
                (h, m)
            } else {
                let h = i32::from_str(part)
                    .with_context(|| format!("parsing timezone hours from '{}'", s))?;
                (h, 0)
            }
        }
        2 => {
            let h = i32::from_str(parts[0])
                .with_context(|| format!("parsing timezone hours from '{}'", s))?;
            let m = i32::from_str(parts[1])
                .with_context(|| format!("parsing timezone minutes from '{}'", s))?;
            (h, m)
        }
        _ => anyhow::bail!("invalid timezone offset format: '{}'", s),
    };

    if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) {
        anyhow::bail!("timezone offset out of range: '{}'", s);
    }

    let seconds = sign * (hours * 3600 + minutes * 60);
    chrono::FixedOffset::east_opt(seconds)
        .with_context(|| format!("invalid timezone offset: '{}'", s))
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Anthropic,
    Openai,
}

impl Config {
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let cfg: Config = serde_yaml::from_str(&text)
            .with_context(|| format!("parsing YAML in {}", path.display()))?;
        cfg.validate()
            .with_context(|| format!("validating {}", path.display()))?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        if self.plans.is_empty() {
            anyhow::bail!("config has no plans (need at least one entry under `plans:`)");
        }
        if self.default_cron.trim().is_empty() {
            anyhow::bail!("default_cron is empty");
        }
        // Validate timezone parses, but keep the string in Config.
        let _ = parse_timezone(&self.timezone)
            .with_context(|| format!("parsing timezone '{}'", self.timezone))?;
        for p in &self.plans {
            if p.name.is_empty() {
                anyhow::bail!("plan with empty `name`");
            }
            if p.url.is_empty() || p.key.is_empty() || p.model.is_empty() {
                anyhow::bail!(
                    "plan '{}': url, key, and model must all be non-empty",
                    p.name
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_config() {
        let yaml = r#"
default_cron: "0 0 1/5 * * *"
plans:
  - name: a
    provider: anthropic
    url: https://api.anthropic.com
    key: "sk-ant-test"
    model: claude-3-5-sonnet-latest
  - name: b
    provider: openai
    url: https://api.example.com/v1
    key: "sk-test"
    model: gpt-4o-mini
    cron: "0 0 */6 * * *"
"#;
        let cfg: Config = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(cfg.plans.len(), 2);
        assert_eq!(cfg.plans[0].provider, Provider::Anthropic);
        assert!(cfg.plans[0].cron.is_none());
        assert_eq!(cfg.plans[1].provider, Provider::Openai);
        assert_eq!(cfg.plans[1].cron.as_deref(), Some("0 0 */6 * * *"));
    }

    #[test]
    fn rejects_unknown_provider() {
        let yaml = r#"
default_cron: "0 0 1/5 * * *"
plans:
  - name: a
    provider: bogus
    url: https://x
    key: k
    model: m
"#;
        assert!(serde_yaml::from_str::<Config>(yaml).is_err());
    }

    #[test]
    fn rejects_empty_plans() {
        let yaml = r#"
default_cron: "0 0 1/5 * * *"
plans: []
"#;
        let cfg: Config = serde_yaml::from_str(yaml).unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn rejects_plan_with_empty_field() {
        let yaml = r#"
default_cron: "0 0 1/5 * * *"
plans:
  - name: a
    provider: anthropic
    url: ""
    key: k
    model: m
"#;
        let cfg: Config = serde_yaml::from_str(yaml).unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn parses_timezone_utc() {
        let off = parse_timezone("UTC").unwrap();
        assert_eq!(off.local_minus_utc(), 0);
    }

    #[test]
    fn parses_timezone_plus08() {
        let off = parse_timezone("+08:00").unwrap();
        assert_eq!(off.local_minus_utc(), 8 * 3600);
        let off = parse_timezone("+0800").unwrap();
        assert_eq!(off.local_minus_utc(), 8 * 3600);
    }

    #[test]
    fn parses_timezone_minus05() {
        let off = parse_timezone("-05:00").unwrap();
        assert_eq!(off.local_minus_utc(), -5 * 3600);
    }

    #[test]
    fn rejects_invalid_timezone() {
        assert!(parse_timezone("PST").is_err());
        assert!(parse_timezone("25:00").is_err());
    }
}
