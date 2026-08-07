use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    /// Default 6-field cron expression (sec min hour dom mon dow)
    pub default_cron: String,
    pub plans: Vec<Plan>,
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
default_cron: "0 0 */5 * * *"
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
default_cron: "0 0 */5 * * *"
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
default_cron: "0 0 */5 * * *"
plans: []
"#;
        let cfg: Config = serde_yaml::from_str(yaml).unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn rejects_plan_with_empty_field() {
        let yaml = r#"
default_cron: "0 0 */5 * * *"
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
}
