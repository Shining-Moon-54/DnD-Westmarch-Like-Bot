//! Load character data from D&D Beyond, or a file uploaded to Discord.
//!
//! NOTE: The character service is not an official public interface. It is
//! contacted only when a player asks for their own import, a moderator approves
//! a character, or once before a session (decisions of the owner), never
//! regularly and never by going around access limits. See docs/*/workflows.md.
use super::ui::{Source, UploadedFile};
use crate::download::{fetch, is_https_host};
use anyhow::{bail, Result};
use reqwest::Url;
use westmarch_core::{beyond, characters::Sheet, guild::refusal};

/// Large characters have about 1 MiB.
const MAX_BYTES: usize = 4 * 1024 * 1024;

fn is_character_service(url: &Url) -> bool {
    is_https_host(url, &["character-service.dndbeyond.com"])
        && url.path().starts_with("/character/v5/character/")
}

fn is_discord_file(url: &Url) -> bool {
    is_https_host(url, &["cdn.discordapp.com"])
}

/// The content of a file that a user has sent.
pub async fn read_upload(file: UploadedFile, max_bytes: usize) -> Result<Vec<u8>> {
    match file {
        UploadedFile::Discord(address) => {
            fetch(Url::parse(&address)?, is_discord_file, max_bytes).await
        }
        UploadedFile::Content(content) if content.len() <= max_bytes => Ok(content),
        UploadedFile::Content(_) => bail!("File too large"),
    }
}

pub async fn load(source: Source) -> Result<Sheet> {
    let json = match source {
        Source::Link(id) => {
            let address =
                format!("https://character-service.dndbeyond.com/character/v5/character/{id}");
            let loaded = fetch(Url::parse(&address)?, is_character_service, MAX_BYTES).await;
            loaded.map_err(|_| refusal(
                "D&D Beyond gibt den Charakter nicht heraus. Stelle ihn dort auf „Public“ oder lade ihn als JSON-Datei hoch.",
                "D&D Beyond does not provide the character. Set it to \"Public\" there or upload it as a JSON file.",
            ))?
        }
        Source::File(file) => read_upload(file, MAX_BYTES).await.map_err(|_| {
            refusal(
                "Die Datei ist nicht lesbar oder größer als 4 MiB.",
                "The file cannot be read or is larger than 4 MiB.",
            )
        })?,
    };
    beyond::parse(&json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_documented_addresses_are_allowed() {
        let service = |url| is_character_service(&Url::parse(url).unwrap());
        assert!(service(
            "https://character-service.dndbeyond.com/character/v5/character/1"
        ));
        for url in [
            "http://character-service.dndbeyond.com/character/v5/character/1",
            "https://character-service.dndbeyond.com/character/v5/other",
            "https://character-service.dndbeyond.com/character/v5/character/../x",
            "https://character-service.dndbeyond.com.attacker.example/character/v5/character/1",
        ] {
            assert!(!service(url), "{url}");
        }
        assert!(!is_discord_file(
            &Url::parse("https://127.0.0.1/a").unwrap()
        ));
    }
}
