use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::contracts::{EngineError, PatchProvider, TaskSlice};

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderConfig {
    pub provider_id: String,
    pub protocol: String,
    pub endpoint: ProviderEndpoint,
    pub auth: ProviderAuth,
    pub model: ProviderModel,
    pub sampling: ProviderSampling,
    pub pricing: ProviderPricing,
    #[serde(default)]
    pub cli: Option<ProviderCli>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderEndpoint {
    pub base_url: String,
    #[serde(default)]
    pub api_version: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderAuth {
    pub strategy: String,
    #[serde(default)]
    pub env_var: Option<String>,
    #[serde(default)]
    pub header_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderModel {
    pub model_id: String,
    pub max_output_tokens: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderSampling {
    pub temperature: f64,
    #[serde(default)]
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderPricing {
    pub input_usd_per_1m_tokens: f64,
    pub output_usd_per_1m_tokens: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderCli {
    pub binary: String,
    #[serde(default)]
    pub batch_args: Vec<String>,
}

pub struct ProviderPatchProvider {
    config: ProviderConfig,
    client: Client,
    max_usd: f64,
    spent_usd: f64,
}

impl ProviderPatchProvider {
    pub fn from_file(path: &Path, max_usd: f64) -> Result<Self, EngineError> {
        let text = fs::read_to_string(path)
            .map_err(|e| EngineError::IoError(format!("{}: {e}", path.display())))?;
        let config: ProviderConfig = toml::from_str(&text)
            .map_err(|e| EngineError::SchemaValidation(format!("provider config: {e}")))?;
        let client = Client::builder()
            .timeout(Duration::from_millis(config.endpoint.timeout_ms))
            .build()
            .map_err(|e| EngineError::SandboxFailure(format!("HTTP client init: {e}")))?;
        Ok(Self {
            config,
            client,
            max_usd,
            spent_usd: 0.0,
        })
    }

    pub fn spent_usd(&self) -> f64 {
        self.spent_usd
    }

    fn resolve_auth_secret(&self) -> Result<Option<String>, EngineError> {
        match self.config.auth.strategy.as_str() {
            "none" | "cli_session" => Ok(None),
            "bearer_env" | "header_env" => {
                let var = self.config.auth.env_var.as_deref().ok_or_else(|| {
                    EngineError::SchemaValidation("missing auth.env_var".to_string())
                })?;
                let secret = env::var(var).map_err(|_| {
                    EngineError::SandboxFailure(format!(
                        "missing environment variable '{var}' for provider '{}'",
                        self.config.provider_id
                    ))
                })?;
                Ok(Some(secret))
            }
            other => Err(EngineError::SchemaValidation(format!(
                "unknown auth strategy '{other}'"
            ))),
        }
    }

    fn record_usage(&mut self, input_tokens: u64, output_tokens: u64) -> Result<(), EngineError> {
        let in_cost =
            (input_tokens as f64 / 1_000_000.0) * self.config.pricing.input_usd_per_1m_tokens;
        let out_cost =
            (output_tokens as f64 / 1_000_000.0) * self.config.pricing.output_usd_per_1m_tokens;
        self.spent_usd = self.spent_usd + in_cost + out_cost;
        if self.spent_usd > self.max_usd && self.max_usd > 0.0 {
            return Err(EngineError::SandboxFailure(format!(
                "USD budget exceeded: {:.4} > {:.4}",
                self.spent_usd, self.max_usd
            )));
        }
        Ok(())
    }

    fn call_openai(&mut self, prompt: &str) -> Result<Vec<u8>, EngineError> {
        let url = format!(
            "{}/chat/completions",
            self.config.endpoint.base_url.trim_end_matches('/')
        );
        let mut body = json!({
            "model": self.config.model.model_id,
            "temperature": self.config.sampling.temperature,
            "max_tokens": self.config.model.max_output_tokens,
            "messages": [
                { "role": "system", "content": SYSTEM_PROMPT },
                { "role": "user", "content": prompt }
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": {
                    "name": "ImplementationPatch",
                    "strict": true,
                    "schema": patch_json_schema()
                }
            }
        });
        if let (Some(seed), Some(map)) = (self.config.sampling.seed, body.as_object_mut()) {
            map.insert("seed".to_string(), json!(seed));
        }

        let mut req = self.client.post(&url).json(&body);
        if let Some(secret) = self.resolve_auth_secret()? {
            req = req.bearer_auth(secret);
        }
        let resp: Value = req
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .and_then(reqwest::blocking::Response::json)
            .map_err(|e| EngineError::SandboxFailure(format!("openai transport error: {e}")))?;

        let in_tok = resp
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let out_tok = resp
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.record_usage(in_tok, out_tok)?;

        let content = resp
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::SandboxFailure("missing OpenAI message content".into()))?;
        Ok(content.as_bytes().to_vec())
    }

    fn call_anthropic(&mut self, prompt: &str) -> Result<Vec<u8>, EngineError> {
        let url = format!(
            "{}/messages",
            self.config.endpoint.base_url.trim_end_matches('/')
        );
        let secret = self
            .resolve_auth_secret()?
            .ok_or_else(|| EngineError::SandboxFailure("missing Anthropic API key".into()))?;
        let api_version = self
            .config
            .endpoint
            .api_version
            .as_deref()
            .unwrap_or("2023-06-01");
        let body = json!({
            "model": self.config.model.model_id,
            "max_tokens": self.config.model.max_output_tokens,
            "system": SYSTEM_PROMPT,
            "messages": [{ "role": "user", "content": prompt }],
            "tools": [{
                "name": "emit_patch",
                "description": "Emit an ImplementationPatch JSON object",
                "input_schema": patch_json_schema()
            }],
            "tool_choice": { "type": "tool", "name": "emit_patch" }
        });

        let resp: Value = self
            .client
            .post(&url)
            .header("x-api-key", secret)
            .header("anthropic-version", api_version)
            .json(&body)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .and_then(reqwest::blocking::Response::json)
            .map_err(|e| EngineError::SandboxFailure(format!("anthropic transport error: {e}")))?;

        let in_tok = resp
            .pointer("/usage/input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let out_tok = resp
            .pointer("/usage/output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.record_usage(in_tok, out_tok)?;

        let input = resp
            .get("content")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|c| c.get("type").and_then(Value::as_str) == Some("tool_use"))
            })
            .and_then(|c| c.get("input"))
            .ok_or_else(|| EngineError::SandboxFailure("missing Anthropic tool_use".into()))?;
        serde_json::to_vec(input)
            .map_err(|e| EngineError::SandboxFailure(format!("serialize tool_use: {e}")))
    }

    fn call_google(&mut self, prompt: &str) -> Result<Vec<u8>, EngineError> {
        let url = format!(
            "{}/models/{}:generateContent",
            self.config.endpoint.base_url.trim_end_matches('/'),
            self.config.model.model_id
        );
        let secret = self
            .resolve_auth_secret()?
            .ok_or_else(|| EngineError::SandboxFailure("missing Gemini API key".into()))?;
        let header_name = self
            .config
            .auth
            .header_name
            .as_deref()
            .unwrap_or("x-goog-api-key");
        let body = json!({
            "systemInstruction": { "parts": [{ "text": SYSTEM_PROMPT }] },
            "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "temperature": self.config.sampling.temperature,
                "maxOutputTokens": self.config.model.max_output_tokens,
                "responseMimeType": "application/json",
                "responseJsonSchema": patch_json_schema()
            }
        });

        let resp: Value = self
            .client
            .post(&url)
            .header(header_name, secret)
            .json(&body)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .and_then(reqwest::blocking::Response::json)
            .map_err(|e| EngineError::SandboxFailure(format!("gemini transport error: {e}")))?;

        let text = resp
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::SandboxFailure("missing Gemini text part".into()))?;
        Ok(text.as_bytes().to_vec())
    }

    fn call_cli_harness(&self, prompt: &str) -> Result<Vec<u8>, EngineError> {
        let cli = self.config.cli.as_ref().ok_or_else(|| {
            EngineError::SchemaValidation("cli_harness provider missing [cli] section".into())
        })?;
        let output = Command::new(&cli.binary)
            .args(&cli.batch_args)
            .arg(prompt)
            .output()
            .map_err(|e| EngineError::SandboxFailure(format!("spawn {}: {e}", cli.binary)))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(EngineError::SandboxFailure(format!(
                "{} failed: {err}",
                cli.binary
            )));
        }
        Ok(output.stdout)
    }
}

impl PatchProvider for ProviderPatchProvider {
    fn next_patch(&mut self, slice: &TaskSlice) -> Result<Vec<u8>, EngineError> {
        let slice_json = serde_json::to_string_pretty(slice)
            .map_err(|e| EngineError::SchemaValidation(format!("serialize TaskSlice: {e}")))?;
        let prompt = format!(
            "Implement the Rust unit described by this TaskSlice JSON and return ONLY a valid ImplementationPatch JSON object:\n{slice_json}"
        );
        match self.config.protocol.as_str() {
            "openai_chat_completions" => self.call_openai(&prompt),
            "anthropic_messages" => self.call_anthropic(&prompt),
            "google_gemini" => self.call_google(&prompt),
            "cli_harness" => self.call_cli_harness(&prompt),
            other => Err(EngineError::UnsupportedFeature(format!(
                "unsupported provider protocol '{other}'"
            ))),
        }
    }
}

const SYSTEM_PROMPT: &str = "You are a deterministic Rust domain-core implementer. \
Return ONLY a valid ImplementationPatch JSON object with unit_id, imports, helper_functions, and function_body_rust. \
Never use unsafe, panic!, unwrap(), expect(), todo!(), #[allow], or forbidden std I/O paths.";

fn patch_json_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["unit_id", "imports", "helper_functions", "function_body_rust"],
        "properties": {
            "unit_id": { "type": "string" },
            "imports": { "type": "array", "items": { "type": "string" } },
            "helper_functions": { "type": "array", "items": { "type": "string" } },
            "function_body_rust": { "type": "string" }
        }
    })
}
