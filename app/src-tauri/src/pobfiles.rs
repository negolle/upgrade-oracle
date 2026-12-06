//! Builds that Path of Building (PoE2) saved on this computer.
//!
//! PoB keeps every saved build as an XML file in `Documents\Path of Building (PoE2)\Builds`
//! (or in the folder picked under Options > "Build save path", stored in Settings.xml).
//! The XML is the same one a build code carries, so a saved build loads exactly like a
//! pasted code. This is how a character imported in PoB with the official login reaches
//! the app: import it in PoB, save, and pick it here.

use crate::buildcode::{MAX_BUILD_BYTES, validate_root};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Subfolder depth PoB users create inside Builds.
const MAX_DEPTH: usize = 4;
const MAX_BUILDS: usize = 300;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PobBuild {
    pub path: String,
    /// File name without `.xml`, which is the name PoB shows in its list.
    pub name: String,
    /// Subfolder inside the builds folder ("" at the top).
    pub folder: String,
    /// Last save, in milliseconds since 1970 (seconds miss a save made in the same second).
    pub modified: u64,
    pub class_name: Option<String>,
    pub ascendancy: Option<String>,
    pub level: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PobFolder {
    /// The builds folder, when it exists.
    pub dir: Option<String>,
    pub builds: Vec<PobBuild>,
}

/// PoB-PoE2's data folder: `Documents\Path of Building (PoE2)`. `UO_POB_USER_DIR`
/// replaces it (tests, or a portable PoB that keeps its data next to the program).
pub fn user_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("UO_POB_USER_DIR") {
        return Some(PathBuf::from(dir));
    }
    dirs::document_dir().map(|d| d.join("Path of Building (PoE2)"))
}

/// The folder PoB saves builds to: the "Build save path" option, else `<user dir>\Builds`.
pub fn builds_dir(user: &Path) -> PathBuf {
    std::fs::read_to_string(user.join("Settings.xml"))
        .ok()
        .and_then(|xml| tag_attr(&xml, "Misc", "buildPath"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| user.join("Builds"))
}

/// Lists the saved builds, most recently saved first.
pub fn list(dir: &Path) -> Vec<PobBuild> {
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    out.truncate(MAX_BUILDS);
    out
}

pub fn folder() -> PobFolder {
    let Some(dir) = user_dir().map(|u| builds_dir(&u)).filter(|d| d.is_dir()) else {
        return PobFolder { dir: None, builds: vec![] };
    };
    PobFolder { builds: list(&dir), dir: Some(dir.to_string_lossy().into_owned()) }
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PobBuild>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            if depth < MAX_DEPTH {
                walk(root, &path, depth + 1, out);
            }
            continue;
        }
        if !is_xml(&path) || meta.len() > MAX_BUILD_BYTES {
            continue;
        }
        let Some(build) = describe(root, &path, &meta) else { continue };
        out.push(build);
    }
}

fn is_xml(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))
}

fn modified(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// Reads the `<Build>` tag at the top of the file for class, ascendancy and level.
fn describe(root: &Path, path: &Path, meta: &std::fs::Metadata) -> Option<PobBuild> {
    let mut head = Vec::with_capacity(8192);
    std::fs::File::open(path).ok()?.take(8192).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    validate_root(&head).ok()?;
    let folder = path
        .parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    Some(PobBuild {
        path: path.to_string_lossy().into_owned(),
        name: path.file_stem()?.to_string_lossy().into_owned(),
        folder,
        modified: modified(meta),
        class_name: tag_attr(&head, "Build", "className").filter(|c| c != "None"),
        ascendancy: tag_attr(&head, "Build", "ascendClassName").filter(|c| c != "None"),
        level: tag_attr(&head, "Build", "level").and_then(|l| l.parse().ok()),
    })
}

/// Last save time of a build file, to notice when PoB saves it again.
pub fn modified_at(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| modified(&m))
}

/// Reads a saved build. Only `.xml` files inside PoB's builds folder are read.
pub fn read(path: &Path) -> Result<String> {
    let dir = user_dir().map(|u| builds_dir(&u)).context("a pasta do Path of Building não foi encontrada")?;
    read_in(&dir, path)
}

fn read_in(dir: &Path, path: &Path) -> Result<String> {
    let dir = dir.canonicalize().context("a pasta de builds do Path of Building não existe")?;
    let file = path.canonicalize().context("o arquivo da build não existe mais; salve de novo no Path of Building")?;
    if !file.starts_with(&dir) || !is_xml(&file) {
        bail!("só dá para abrir builds da pasta do Path of Building");
    }
    let mut xml = Vec::new();
    std::fs::File::open(&file).and_then(|f| f.take(MAX_BUILD_BYTES + 1).read_to_end(&mut xml))
        .context("não foi possível ler o arquivo da build")?;
    if xml.len() as u64 > MAX_BUILD_BYTES {
        bail!("o arquivo da build excede o limite de 20 MiB");
    }
    let xml = String::from_utf8(xml).context("o XML da build não está em UTF-8")?;
    validate_root(&xml)?;
    Ok(xml)
}

/// Value of `name="..."` in the first `<tag ...>` of `xml`, with XML entities decoded.
fn tag_attr(xml: &str, tag: &str, name: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut from = 0;
    let start = loop {
        let i = from + xml[from..].find(&open)?;
        let next = xml[i + open.len()..].chars().next()?;
        if next.is_whitespace() || next == '>' || next == '/' {
            break i;
        }
        from = i + open.len();
    };
    let end = start + xml[start..].find('>')?;
    let tag_text = &xml[start..end];
    let key = format!(" {name}=\"");
    let key_at = tag_text.find(&key).or_else(|| tag_text.find(&format!("\t{name}=\"")).or_else(|| tag_text.find(&format!("\n{name}=\""))))?;
    let value_start = key_at + key.len();
    let value_end = value_start + tag_text[value_start..].find('"')?;
    Some(unescape(&tag_text[value_start..value_end]))
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildcode;

    const FIXTURE: &str = include_str!("../../../fixtures/ranger-lightning-arrow.txt");

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("uo-pobfiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_attributes() {
        let xml = r#"<?xml version="1.0"?><PathOfBuilding2><Builder/><Build level="92" className="Ranger" ascendClassName="Deadeye" mainSocketGroup="1"><PlayerStat/></Build></PathOfBuilding2>"#;
        assert_eq!(tag_attr(xml, "Build", "level").as_deref(), Some("92"));
        assert_eq!(tag_attr(xml, "Build", "className").as_deref(), Some("Ranger"));
        assert_eq!(tag_attr(xml, "Build", "ascendClassName").as_deref(), Some("Deadeye"));
        assert_eq!(tag_attr(xml, "Build", "missing"), None);
        assert_eq!(tag_attr(r#"<Misc buildPath="C:\Builds &amp; more\"/>"#, "Misc", "buildPath").as_deref(), Some(r"C:\Builds & more\"));
    }

    #[test]
    fn lists_saved_builds_newest_first() {
        let root = temp_dir("list");
        let xml = buildcode::decode(FIXTURE).unwrap();
        std::fs::create_dir_all(root.join("Liga")).unwrap();
        std::fs::write(root.join("Liga").join("Arqueira.xml"), &xml).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(root.join("Nova.xml"), &xml).unwrap();
        std::fs::write(root.join("notas.txt"), "x").unwrap();
        std::fs::write(root.join("outra.xml"), "<x/>").unwrap();

        let builds = list(&root);
        assert_eq!(builds.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Nova", "Arqueira"]);
        assert_eq!(builds[1].folder, "Liga");
        assert_eq!(builds[0].class_name.as_deref(), Some("Ranger"));
        assert!(builds[0].level.is_some());

        assert!(read_in(&root, Path::new(&builds[1].path)).unwrap().contains("Lightning Arrow"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_files_outside_the_folder() {
        let root = temp_dir("outside");
        let other = temp_dir("other");
        let xml = buildcode::decode(FIXTURE).unwrap();
        std::fs::write(other.join("fora.xml"), &xml).unwrap();
        std::fs::write(root.join("b.txt"), &xml).unwrap();
        assert!(read_in(&root, &other.join("fora.xml")).is_err());
        assert!(read_in(&root, &root.join("b.txt")).is_err());
        assert!(read_in(&root, &root.join("nada.xml")).is_err());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn rejects_local_poe1_builds() {
        let root = temp_dir("poe1");
        let file = root.join("PoE1.xml");
        std::fs::write(&file, "<PathOfBuilding/>").unwrap();
        assert!(read_in(&root, &file).unwrap_err().to_string().contains("PoE1"));
        assert!(list(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_build_path_from_settings() {
        let user = temp_dir("settings");
        let custom = temp_dir("custom");
        assert_eq!(builds_dir(&user), user.join("Builds"));
        std::fs::write(
            user.join("Settings.xml"),
            format!(r#"<PathOfBuilding><Misc buildSortMode="NAME" buildPath="{}"/></PathOfBuilding>"#, custom.display()),
        )
        .unwrap();
        assert_eq!(builds_dir(&user), custom);
        let _ = std::fs::remove_dir_all(&user);
        let _ = std::fs::remove_dir_all(&custom);
    }
}
