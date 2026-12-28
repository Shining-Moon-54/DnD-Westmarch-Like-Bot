//! Connection to the provider of the AI, and `westmarch ai ...`.
//!
//! NOTE: Only `Bot::work` may use it, after a person has asked for it. There
//! are no calls in the background (decision of the owner).
use crate::{cli::AiCommand, credentials, download::ask_provider};
use anyhow::{anyhow, bail, ensure, Context, Result};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::IpAddr;
use westmarch_core::{
    ai::Prompt,
    config::{atomic_write, Paths},
    guild::refusal,
    vault::Vault,
};
use zeroize::Zeroizing;

/// The API version of Anthropic that `anthropic_request` was written for.
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Enough for a long answer and for the thoughts of the model before it.
const MAX_TOKENS: u32 = 16_000;

/// Saved encrypted in `ai.toml`. Nearly all providers and programs for the own
/// computer understand the protocol of OpenAI; only Anthropic has its own.
#[derive(Clone, Serialize, Deserialize)]
pub struct Provider {
    /// For example `https://api.openai.com/v1`, without a slash at the end.
    address: String,
    model: String,
    /// Empty for programs that need none.
    key: Zeroizing<String>,
}

/// Without encryption only within the own network, where Ollama often runs on
/// a stronger computer than the bot.
fn is_allowed(url: &Url) -> bool {
    let is_near = || {
        let host = url.host_str().unwrap_or_default();
        host == "localhost"
            || matches!(host.parse(), Ok(IpAddr::V4(ip)) if ip.is_loopback() || ip.is_private())
    };
    let is_plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    is_plain && (url.scheme() == "https" || (url.scheme() == "http" && is_near()))
}

impl Provider {
    pub fn new(address: &str, model: &str, key: &str) -> Result<Self> {
        let address = address.trim().trim_end_matches('/');
        let url = Url::parse(address).ok().filter(is_allowed);
        url.context("Invalid address; HTTPS is needed outside the own network / Ungültige Adresse; außerhalb des eigenen Netzwerks ist HTTPS nötig")?;
        let (model, key) = (model.trim(), key.trim());
        ensure!(!model.is_empty(), "The model is missing / Das Modell fehlt");
        // Anything else cannot be part of a request.
        ensure!(
            key.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid key / Ungültiger Schlüssel"
        );
        Ok(Self {
            address: address.into(),
            model: model.into(),
            key: Zeroizing::new(key.into()),
        })
    }

    /// The saved provider, if there is one.
    pub fn load(paths: &Paths, passphrase: &str) -> Result<Option<Self>> {
        if !paths.ai().exists() {
            return Ok(None);
        }
        let saved = Vault::load(&paths.ai())?.decrypt(passphrase)?;
        // NOTE: Errors of the parser could quote the key.
        let provider = serde_json::from_str(&saved).map_err(|_| anyhow!("Invalid ai.toml"))?;
        Ok(Some(provider))
    }

    fn save(&self, paths: &Paths, passphrase: &str) -> Result<()> {
        let secret = Zeroizing::new(serde_json::to_string(self)?);
        let vault = Vault::encrypt(&secret, passphrase)?;
        atomic_write(&paths.ai(), toml::to_string_pretty(&vault)?.as_bytes())
    }

    /// Where questions are sent, so that people know who reads them.
    pub fn host(&self) -> String {
        let url = Url::parse(&self.address).ok();
        let host = url.as_ref().and_then(Url::host_str);
        host.unwrap_or_default().to_owned()
    }

    fn is_anthropic(&self) -> bool {
        self.host() == "api.anthropic.com"
    }

    /// Address, headers and content of a request.
    fn request(&self, prompt: &Prompt) -> (String, Vec<(&'static str, String)>, Value) {
        let user = json!({ "role": "user", "content": prompt.text });
        let key = self.key.to_string();
        if self.is_anthropic() {
            let headers = vec![
                ("x-api-key", key),
                ("anthropic-version", ANTHROPIC_VERSION.into()),
            ];
            let body = json!({
                "model": self.model, "max_tokens": MAX_TOKENS,
                "system": prompt.system, "messages": [user],
            });
            return (format!("{}/messages", self.address), headers, body);
        }
        // NOTE: OpenAI refuses the old name for newer models, and others do not
        // know the new one.
        let limit = match self.host().as_str() {
            "api.openai.com" => "max_completion_tokens",
            _ => "max_tokens",
        };
        let headers = if key.is_empty() {
            Vec::new()
        } else {
            vec![("authorization", format!("Bearer {key}"))]
        };
        let system = json!({ "role": "system", "content": prompt.system });
        let body = json!({
            "model": self.model, limit: MAX_TOKENS, "messages": [system, user],
        });
        (format!("{}/chat/completions", self.address), headers, body)
    }

    /// Ask once and return the text of the answer.
    ///
    /// NOTE: Nothing from an error of the provider is shown or logged, because
    /// it can quote the key or the question.
    pub async fn ask(&self, prompt: &Prompt) -> Result<String> {
        let (address, headers, body) = self.request(prompt);
        let url = Url::parse(&address)?;
        let answer = ask_provider(url, &headers, &body).await;
        let Ok((status, bytes)) = answer else {
            eprintln!("The AI provider did not answer.");
            return Err(refusal(
                "Die KI antwortet gerade nicht. Bitte später noch einmal versuchen.",
                "The AI does not answer at the moment. Please try again later.",
            ));
        };
        if !status.is_success() {
            eprintln!("The AI provider answered with HTTP {status}.");
            return Err(explain(status));
        }
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        read_answer(&answer)
    }
}

fn explain(status: StatusCode) -> anyhow::Error {
    match status.as_u16() {
        401 | 403 => refusal(
            "Der KI-Anbieter lehnt den Schlüssel ab. Ein Administrator muss ihn mit `westmarch ai setup` neu eingeben.",
            "The AI provider refuses the key. An administrator has to enter it again with `westmarch ai setup`.",
        ),
        402 | 429 => refusal(
            "Beim KI-Anbieter ist das Limit oder das Guthaben erschöpft. Bitte später noch einmal versuchen.",
            "The limit or the credit at the AI provider is used up. Please try again later.",
        ),
        400 | 404 | 422 => refusal(
            "Der KI-Anbieter versteht die Anfrage nicht. Ein Administrator sollte Adresse und Modell prüfen.",
            "The AI provider does not understand the request. An administrator should check address and model.",
        ),
        _ => refusal(
            "Beim KI-Anbieter gibt es gerade eine Störung. Bitte später noch einmal versuchen.",
            "The AI provider has a problem at the moment. Please try again later.",
        ),
    }
}

fn refused() -> anyhow::Error {
    refusal(
        "Die KI möchte darauf nicht antworten.",
        "The AI does not want to answer this.",
    )
}

/// The text of an answer in either protocol.
fn read_answer(answer: &Value) -> Result<String> {
    let choice = &answer["choices"][0];
    let reason = answer["stop_reason"].as_str();
    let reason = reason.or(choice["finish_reason"].as_str());
    // OpenAI can also refuse within a normal answer.
    let is_refused = choice["message"]["refusal"].is_string();
    match reason {
        _ if is_refused => return Err(refused()),
        Some("refusal" | "content_filter") => return Err(refused()),
        Some("max_tokens" | "length") => {
            return Err(refusal(
                "Die Antwort der KI wurde zu lang. Bitte enger fragen.",
                "The answer of the AI became too long. Please ask for less.",
            ));
        }
        _ => {}
    }
    let blocks = answer["content"].as_array().into_iter().flatten();
    let texts = blocks.filter(|block| block["type"] == "text");
    let mut text: String = texts.filter_map(|block| block["text"].as_str()).collect();
    if let Some(content) = choice["message"]["content"].as_str() {
        text.push_str(content);
    }
    let text = without_thoughts(&text).trim();
    if text.is_empty() {
        eprintln!("The AI provider answered without a text.");
        return Err(refusal(
            "Die KI hat nichts geantwortet. Bitte noch einmal versuchen.",
            "The AI answered nothing. Please try again.",
        ));
    }
    Ok(text.to_owned())
}

/// Some models on the own computer write down their thoughts first.
fn without_thoughts(text: &str) -> &str {
    let thoughts = text.trim_start().starts_with("<think>");
    let end = text.split_once("</think>").filter(|_| thoughts);
    end.map_or(text, |(_, answer)| answer)
}

pub async fn run(paths: &Paths, command: AiCommand) -> Result<()> {
    match command {
        AiCommand::Setup { address, model } => setup(paths, address, model).await,
        AiCommand::Remove => {
            if !paths.ai().exists() {
                bail!("No AI provider is configured / Es ist kein KI-Anbieter eingerichtet");
            }
            std::fs::remove_file(paths.ai())?;
            println!("Removed; restart the bot. / Entfernt; bitte den Bot neu starten.");
            Ok(())
        }
    }
}

/// Ask for the provider, try it out, then save it.
async fn setup(paths: &Paths, address: Option<String>, model: Option<String>) -> Result<()> {
    // Checks the passphrase before anything is typed in.
    let passphrase = credentials::unlock(paths)?.passphrase;
    let address = match address {
        Some(address) => address,
        None => {
            println!("Examples / Beispiele:\n  https://api.anthropic.com/v1\n  https://api.openai.com/v1\n  https://generativelanguage.googleapis.com/v1beta/openai\n  https://openrouter.ai/api/v1\n  http://localhost:11434/v1 (Ollama)");
            credentials::prompt("Address / Adresse: ")?
        }
    };
    let model = match model {
        Some(model) => model,
        None => credentials::prompt("Model / Modell: ")?,
    };
    let key = match std::env::var("WESTMARCH_AI_KEY") {
        Ok(key) => Zeroizing::new(key),
        Err(_) => Zeroizing::new(rpassword::prompt_password(
            "Key, stays invisible; empty if none is needed / Schlüssel, bleibt unsichtbar; leer, wenn keiner nötig ist: ",
        )?),
    };
    let provider = Provider::new(&address, &model, &key)?;
    let hello = Prompt {
        system: "This is a connection test.".into(),
        text: "Answer with the word OK.".into(),
    };
    println!("Testing the connection … / Verbindung wird getestet …");
    provider
        .ask(&hello)
        .await
        .context("Nothing was saved / Nichts wurde gespeichert")?;
    provider.save(paths, &passphrase)?;
    println!("Saved encrypted. Restart the bot and switch on the AI in its settings. / Verschlüsselt gespeichert. Bitte den Bot neu starten und die KI in den Einstellungen einschalten.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(address: &str) -> Result<Provider> {
        Provider::new(address, "model", "key")
    }

    #[test]
    fn only_secure_or_near_addresses_are_accepted() {
        for address in [
            "https://api.openai.com/v1/",
            "http://localhost:11434/v1",
            "http://192.168.1.20:11434/v1",
        ] {
            assert!(provider(address).is_ok(), "{address}");
        }
        for address in [
            "http://api.openai.com/v1",
            "http://8.8.8.8/v1",
            "http://192.168.1.20.example.org/v1",
            "https://user:secret@example.org/v1",
            "https://example.org/v1?key=1",
            "file:///etc/passwd",
            "",
        ] {
            assert!(provider(address).is_err(), "{address}");
        }
        assert!(Provider::new("https://example.org", "m", "a\nb").is_err());
    }

    #[test]
    fn both_protocols_are_spoken() {
        let prompt = Prompt {
            system: "rules".into(),
            text: "question".into(),
        };
        let request = |address| provider(address).unwrap().request(&prompt);
        let (address, headers, body) = request("https://api.anthropic.com/v1");
        assert_eq!(address, "https://api.anthropic.com/v1/messages");
        assert_eq!(headers[0], ("x-api-key", "key".into()));
        assert_eq!(body["system"], "rules");
        assert_eq!(body["messages"][0]["content"], "question");

        let (address, headers, body) = request("https://api.openai.com/v1/");
        assert_eq!(address, "https://api.openai.com/v1/chat/completions");
        assert_eq!(headers[0], ("authorization", "Bearer key".into()));
        assert_eq!(body["messages"][1]["content"], "question");
        assert!(body["max_completion_tokens"].is_number());
        let (_, _, body) = request("http://localhost:11434/v1");
        assert!(body["max_tokens"].is_number());
    }

    #[test]
    fn answers_are_read() {
        let anthropic = json!({ "stop_reason": "end_turn", "content": [
            { "type": "thinking", "thinking": "hm" }, { "type": "text", "text": " Ja. " },
        ]});
        let openai = |text: &str, reason: &str| {
            json!({ "choices": [{
                "finish_reason": reason, "message": { "role": "assistant", "content": text },
            }]})
        };
        assert_eq!(read_answer(&anthropic).unwrap(), "Ja.");
        let thoughts = openai("<think>hm</think>\nJa.", "stop");
        assert_eq!(read_answer(&thoughts).unwrap(), "Ja.");
        for wrong in [
            openai("Halb", "length"),
            openai("", "stop"),
            json!({ "stop_reason": "refusal", "content": [] }),
            json!({ "choices": [{ "message": { "content": null, "refusal": "No" } }] }),
            json!("text"),
            Value::Null,
        ] {
            assert!(read_answer(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_provider_is_saved_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        assert!(Provider::load(&paths, "secret").unwrap().is_none());
        let saved = Provider::new("https://example.org/v1", "model", "very-secret").unwrap();
        saved.save(&paths, "secret").unwrap();
        let file = std::fs::read_to_string(paths.ai()).unwrap();
        assert!(!file.contains("very-secret") && !file.contains("example.org"));
        let loaded = Provider::load(&paths, "secret").unwrap().unwrap();
        assert_eq!(
            (loaded.host().as_str(), loaded.key.as_str()),
            ("example.org", "very-secret")
        );
        assert!(Provider::load(&paths, "wrong!").is_err());
    }
}
