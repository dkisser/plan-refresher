// Direct HTTP calls to the Anthropic Messages API and OpenAI Chat Completions API.
// We use reqwest directly (rather than the anthropic-rs / async-openai wrappers) because:
//   1. The call surface we need is tiny — one prompt, one reply.
//   2. reqwest's API is stable; SDK wrapper APIs churn across versions.
//   3. Easy to verify behaviorally; no opaque dependency.
//
// To swap in a higher-level SDK later, replace `refresh_anthropic` / `refresh_openai`
// and keep the same `pub async fn refresh(plan: &Plan) -> Result<String>` signature.

use crate::config::{Plan, Provider};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const PROMPT: &str = "Hello! Who are you?";
const MAX_TOKENS: u32 = 64;
const HTTP_TIMEOUT_SECS: u64 = 30;

pub async fn refresh(plan: &Plan) -> Result<String> {
    match plan.provider {
        Provider::Anthropic => refresh_anthropic(plan).await,
        Provider::Openai => refresh_openai(plan).await,
    }
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
        .expect("building reqwest client")
}

// ---------- Anthropic Messages API ----------
// POST {url}/v1/messages
//   Headers: x-api-key, anthropic-version: 2023-06-01, content-type: application/json
//   Body:    { model, max_tokens, messages: [{role, content}] }

async fn refresh_anthropic(plan: &Plan) -> Result<String> {
    #[derive(Serialize)]
    struct Req<'a> {
        model: &'a str,
        max_tokens: u32,
        messages: Vec<Msg<'a>>,
    }
    #[derive(Serialize)]
    struct Msg<'a> {
        role: &'a str,
        content: &'a str,
    }
    #[derive(Deserialize)]
    struct Resp {
        content: Vec<Block>,
    }
    #[derive(Deserialize)]
    struct Block {
        #[serde(rename = "type")]
        kind: String,
        #[serde(default)]
        text: String,
    }

    let url = format!("{}/v1/messages", plan.url.trim_end_matches('/'));
    let body = Req {
        model: &plan.model,
        max_tokens: MAX_TOKENS,
        messages: vec![Msg {
            role: "user",
            content: PROMPT,
        }],
    };

    let resp = http_client()
        .post(&url)
        .header("x-api-key", plan.key.trim())
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .with_context(|| format!("POST {}", url))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("anthropic HTTP {}: {}", status, body));
    }

    let parsed: Resp = resp.json().await.context("parsing anthropic response")?;
    parsed
        .content
        .into_iter()
        .find(|b| b.kind == "text")
        .map(|b| b.text)
        .ok_or_else(|| anyhow!("anthropic response had no text block"))
}

// ---------- OpenAI Chat Completions API ----------
// POST {url}/chat/completions
//   Headers: Authorization: Bearer <key>, content-type: application/json
//   Body:    { model, max_tokens, messages: [{role, content}] }

async fn refresh_openai(plan: &Plan) -> Result<String> {
    #[derive(Serialize)]
    struct Req<'a> {
        model: &'a str,
        max_tokens: u32,
        messages: Vec<Msg<'a>>,
    }
    #[derive(Serialize)]
    struct Msg<'a> {
        role: &'a str,
        content: &'a str,
    }
    #[derive(Deserialize)]
    struct Resp {
        choices: Vec<Choice>,
    }
    #[derive(Deserialize)]
    struct Choice {
        message: RespMsg,
    }
    #[derive(Deserialize)]
    struct RespMsg {
        #[serde(default)]
        content: String,
    }

    let url = format!("{}/chat/completions", plan.url.trim_end_matches('/'));
    let body = Req {
        model: &plan.model,
        max_tokens: MAX_TOKENS,
        messages: vec![Msg {
            role: "user",
            content: PROMPT,
        }],
    };

    let resp = http_client()
        .post(&url)
        .bearer_auth(plan.key.trim())
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .with_context(|| format!("POST {}", url))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("openai HTTP {}: {}", status, body));
    }

    let parsed: Resp = resp.json().await.context("parsing openai response")?;
    parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content)
        .ok_or_else(|| anyhow!("openai response had no choices"))
}
