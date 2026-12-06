//! Path of Building build codes: URL-safe base64 of zlib-compressed XML.

use anyhow::{Context, Result, bail};
use base64::Engine;
use flate2::read::ZlibDecoder;
use std::io::Read;

pub(crate) const MAX_BUILD_BYTES: u64 = 20 * 1024 * 1024;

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
    let mut xml = Vec::new();
    ZlibDecoder::new(&bytes[..])
        .take(MAX_BUILD_BYTES + 1)
        .read_to_end(&mut xml)
        .context("não foi possível descomprimir o código da build")?;
    if xml.len() as u64 > MAX_BUILD_BYTES {
        bail!("a build descomprimida excede o limite de 20 MiB");
    }
    let xml = String::from_utf8(xml).context("o XML da build não está em UTF-8")?;
    validate_root(&xml)?;
    Ok(xml)
}

pub(crate) fn validate_root(xml: &str) -> Result<()> {
    let mut head = xml.trim_start_matches('\u{feff}').trim_start();
    loop {
        let prolog = head.strip_prefix("<?").map(|s| (s, "?>"))
            .or_else(|| head.strip_prefix("<!--").map(|s| (s, "-->")));
        let Some((body, end)) = prolog else { break };
        head = body.split_once(end).map_or("", |(_, rest)| rest.trim_start());
    }
    let root = head.strip_prefix('<').and_then(|s| {
        s.split_once([' ', '\t', '\r', '\n', '/', '>']).map(|(name, _)| name)
    });
    match root {
        Some("PathOfBuilding2") => Ok(()),
        Some("PathOfBuilding") => bail!("builds do PoE1 não servem no Upgrade Oracle; use uma build do Path of Building para PoE2"),
        _ => bail!("o XML da build precisa ter a raiz <PathOfBuilding2>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../fixtures/ranger-lightning-arrow.txt");

    #[test]
    fn decodes_fixture() {
        let xml = decode(FIXTURE).unwrap();
        assert!(xml.contains("<PathOfBuilding2>"));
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

    fn encode(xml: &[u8]) -> String {
        use std::io::Write;
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(xml).unwrap();
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(encoder.finish().unwrap())
    }

    #[test]
    fn rejects_oversized_decompressed_build() {
        let mut xml = b"<PathOfBuilding2>".to_vec();
        xml.resize(MAX_BUILD_BYTES as usize + 1, b' ');
        xml.extend_from_slice(b"</PathOfBuilding2>");
        assert!(decode(&encode(&xml)).unwrap_err().to_string().contains("20 MiB"));
    }

    #[test]
    fn rejects_poe1_and_requires_poe2_at_the_root() {
        let code = encode(b"<?xml version=\"1.0\"?><!-- comment --><PathOfBuilding><PathOfBuilding2/></PathOfBuilding>");
        assert!(decode(&code).unwrap_err().to_string().contains("PoE1"));
        assert!(validate_root("<wrapper><PathOfBuilding2/></wrapper>").is_err());
        assert!(validate_root("<PathOfBuilding20/>").is_err());
        assert!(validate_root("\u{feff}<?xml version=\"1.0\"?>\n<!-- comment -->\n<PathOfBuilding2/>").is_ok());
    }
}
