//! Path of Building build codes: URL-safe base64 of zlib-compressed XML.

use anyhow::{Context, Result, bail};
use base64::Engine;
use flate2::read::ZlibDecoder;
use std::io::Read;

/// Decodes a pasted build code into PoB's XML.
///
/// Accepts both the URL-safe alphabet PoB exports and the standard one, with or
/// without padding, and ignores whitespace from copy and paste.
pub fn decode(code: &str) -> Result<String> {
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    if cleaned.is_empty() {
        bail!("o código da build está vazio");
    }
    let trimmed = cleaned.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(trimmed)
        .context("o código não é base64 válido; copie o código inteiro do Path of Building")?;
    let mut xml = String::new();
    ZlibDecoder::new(&bytes[..])
        .read_to_string(&mut xml)
        .context("não foi possível descomprimir o código da build")?;
    if !xml.contains("<PathOfBuilding") {
        bail!("o código não parece ser de uma build do Path of Building");
    }
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../fixtures/ranger-lightning-arrow.txt");

    #[test]
    fn decodes_fixture() {
        let xml = decode(FIXTURE).unwrap();
        assert!(xml.contains("<PathOfBuilding"));
        assert!(xml.contains("Lightning Arrow"));
    }

    #[test]
    fn tolerates_whitespace_and_padding() {
        let mut code = FIXTURE.trim().to_string();
        code.insert(10, '\n');
        code.push_str("==");
        assert!(decode(&code).is_ok());
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode("").is_err());
        assert!(decode("not a build").is_err());
    }
}
