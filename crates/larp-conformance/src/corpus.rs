//! The corpus scanner: remap what the repo already knows into a manifest.
//!
//! FineWine's correctness knowledge lives in three places — `shaders/replace/`
//! (hand-written HLSL for programs whose translation is the wrong shape),
//! `shaders/disabled/` (programs turned off entirely), and
//! `crates/larp-shader/src/emit/by_hash/` (per-hash code patches, lowering
//! rules, whole-program rules, selection lists). This module walks those files
//! and emits one machine-readable manifest: every hand-fix becomes a regression
//! entry a future oracle run must keep passing, and the counts become the
//! denominator of the coverage metric.
//!
//! Parsing is deliberately dumb and line-based: the tables are Rust source, so
//! a structural scan for 16-hex-digit keys (bare or `0x`-prefixed with
//! underscores) finds the entries without pretending to understand the
//! compiler's front end.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `<hash>.<stage>.hlsl` under `shaders/replace/`.
    Replacement,
    /// `shaders/disabled/`: the program is left out of the run.
    Disabled,
    /// `by_hash/code.rs`: a stretch of GFX10 code swapped before decode.
    CodePatch,
    /// `by_hash/rules.rs`: per-program lowering rules.
    LoweringRule,
    /// `by_hash/whole.rs`: whole-program form rules.
    WholeProgramRule,
    /// The remaining by_hash selection lists.
    SelectList,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Replacement => "replacement",
            Kind::Disabled => "disabled",
            Kind::CodePatch => "code_patch",
            Kind::LoweringRule => "lowering_rule",
            Kind::WholeProgramRule => "whole_program_rule",
            Kind::SelectList => "select_list",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// The key as the file states it (a 16-hex-digit identifier).
    pub key: String,
    /// The program hash when the file names it separately (e.g. rules.rs's
    /// quoted program name); else the key is the identifier.
    pub program_hash: Option<String>,
    pub stage: Option<String>,
    pub kind: Kind,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub replacement_files: usize,
    pub replacements: usize,
    pub supporting_files: usize,
    pub disabled: usize,
    /// by_hash file -> entry count.
    pub by_hash: BTreeMap<String, usize>,
    pub by_hash_total: usize,
    /// Distinct program identifiers across every source.
    pub unique_program_keys: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Corpus {
    pub entries: Vec<Entry>,
    pub stats: Stats,
}

/// Scan a FineWine checkout rooted at `root`.
pub fn scan_repo(root: &Path) -> Result<Corpus, String> {
    let mut corpus = Corpus::default();
    let mut keys: BTreeSet<String> = BTreeSet::new();

    let replace = root.join("shaders").join("replace");
    scan_shader_dir(&replace, Kind::Replacement, &mut corpus, &mut keys)?;

    let disabled = root.join("shaders").join("disabled");
    scan_shader_dir(&disabled, Kind::Disabled, &mut corpus, &mut keys)?;

    let by_hash = root.join("crates/larp-shader/src/emit/by_hash");
    scan_by_hash(&by_hash, &mut corpus, &mut keys)?;

    corpus.stats.unique_program_keys = keys.len();
    Ok(corpus)
}

fn scan_shader_dir(
    dir: &Path,
    kind: Kind,
    corpus: &mut Corpus,
    keys: &mut BTreeSet<String>,
) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(()), // directory absent: nothing to add
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() >= 3
            && parts[0].len() == 16
            && is_hex(parts[0])
            && parts.last() == Some(&"hlsl")
        {
            let stage = parts[1].to_string();
            corpus.entries.push(Entry {
                key: parts[0].to_string(),
                program_hash: None,
                stage: Some(stage),
                kind,
                note: format!("{kind:?} shader, stage {}", parts[1]),
            });
            keys.insert(parts[0].to_string());
            match kind {
                Kind::Replacement => corpus.stats.replacements += 1,
                Kind::Disabled => corpus.stats.disabled += 1,
                _ => {}
            }
        } else if kind == Kind::Replacement {
            // `.views` / `.interface` / `.hlsli` support files
            corpus.stats.supporting_files += 1;
        }
        if kind == Kind::Replacement {
            corpus.stats.replacement_files += 1;
        }
    }
    Ok(())
}

fn scan_by_hash(
    dir: &Path,
    corpus: &mut Corpus,
    keys: &mut BTreeSet<String>,
) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".rs") {
            continue;
        }
        let src = match fs::read_to_string(entry.path()) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let kind = match name.as_str() {
            "code.rs" => Kind::CodePatch,
            "rules.rs" => Kind::LoweringRule,
            "whole.rs" => Kind::WholeProgramRule,
            _ => Kind::SelectList,
        };
        let found = scan_hex_keys(&src);
        let count = found.len();
        for (pos, key) in &found {
            keys.insert(key.clone());
            let (program_hash, note) = if kind == Kind::LoweringRule {
                match find_quoted_program_after(&src, *pos) {
                    Some((hash, name)) => (Some(hash), name),
                    None => (None, String::new()),
                }
            } else {
                (None, String::new())
            };
            corpus.entries.push(Entry {
                key: key.clone(),
                program_hash,
                stage: None,
                kind,
                note,
            });
        }
        corpus.stats.by_hash.insert(name.clone(), count);
        corpus.stats.by_hash_total += count;
    }
    Ok(())
}

/// All `0x`-prefixed literals (underscores allowed) that normalise to exactly
/// 16 hex digits, with their byte position in the source.
fn scan_hex_keys(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if (bytes[i] == b'0' && bytes[i + 1] == b'x') || (bytes[i] == b'0' && bytes[i + 1] == b'X')
        {
            let start = i;
            let mut j = i + 2;
            let mut hex = String::new();
            while j < bytes.len() && (bytes[j].is_ascii_hexdigit() || bytes[j] == b'_') {
                if bytes[j] != b'_' {
                    hex.push(bytes[j] as char);
                }
                j += 1;
            }
            if hex.len() == 16 {
                out.push((start, hex.to_lowercase()));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// After the key literal at byte `pos`, the next quoted string's leading
/// 16-hex token is the program hash and its remainder the note (the rules.rs
/// entry shape: `(0xKEY, "hash name", Rules { .. })`).
fn find_quoted_program_after(src: &str, pos: usize) -> Option<(String, String)> {
    let tail = &src[pos..];
    let quote = tail.find('"')?;
    let rest = &tail[quote + 1..];
    let end = rest.find('"')?;
    let quoted = &rest[..end];
    let mut parts = quoted.split(' ');
    let first = parts.next().unwrap_or("");
    if first.len() == 16 && first.chars().all(|c| c.is_ascii_hexdigit()) {
        let note = parts.collect::<Vec<_>>().join(" ");
        Some((first.to_string(), note))
    } else {
        None
    }
}

impl Corpus {
    /// A hand-rolled JSON manifest (no serde: the crate is dependency-free).
    pub fn manifest_json(&self) -> String {
        let mut out = String::from("{\n  \"entries\": [\n");
        for (i, e) in self.entries.iter().enumerate() {
            let comma = if i + 1 < self.entries.len() { "," } else { "" };
            out.push_str(&format!(
                "    {{\"key\": \"{}\", \"program\": {}, \"stage\": {}, \"kind\": \"{}\", \"note\": \"{}\"}}{}\n",
                e.key,
                e.program_hash.as_deref().map(|h| format!("\"{h}\"")).unwrap_or_else(|| "null".into()),
                e.stage.as_deref().map(|s| format!("\"{s}\"")).unwrap_or_else(|| "null".into()),
                e.kind.name(),
                escape(e.note.trim()),
                comma,
            ));
        }
        out.push_str("  ],\n");
        out.push_str(&format!(
            "  \"stats\": {{\"replacements\": {}, \"supporting_files\": {}, \"disabled\": {}, \"by_hash_total\": {}, \"by_hash\": {{",
            self.stats.replacements, self.stats.supporting_files, self.stats.disabled, self.stats.by_hash_total,
        ));
        let n = self.stats.by_hash.len();
        for (i, (file, count)) in self.stats.by_hash.iter().enumerate() {
            out.push_str(&format!(
                "\"{}\": {}{}",
                escape(file),
                count,
                if i + 1 < n { ", " } else { "" }
            ));
        }
        out.push_str(&format!(
            "}}, \"unique_program_keys\": {}}}\n}}\n",
            self.stats.unique_program_keys
        ));
        out
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "'").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_scanner_finds_underscored_literals() {
        let src = "const A: &[u32] = &[0xBE81_0380, 0xBF80_0000];\n(0xcdbe_f7a4_c5a6_bfb2, \"2da4beb386509b77 CS_Alph\", Rules { swizzle_exec: true }),\nfnv: 0xbb0a_7864_d480_5479,\n";
        let found = scan_hex_keys(src);
        let keys: Vec<String> = found.iter().map(|(_, k)| k.clone()).collect();
        assert!(keys.contains(&"cdbe_f7a4_c5a6_bfb2".replace('_', "").to_lowercase()));
        assert!(keys.contains(&"bb0a_7864_d480_5479".replace('_', "").to_lowercase()));
        assert_eq!(keys.len(), 2); // the 8-hex instruction words are filtered out
    }

    #[test]
    fn quoted_program_extraction() {
        let src = "(0x1009d1166a927375, \"0ae69044bfd15035 CS_RaytracingResolve\", Rules {}),";
        let found = scan_hex_keys(src);
        assert_eq!(found.len(), 1);
        let (hash, note) = find_quoted_program_after(src, found[0].0).unwrap();
        assert_eq!(hash, "0ae69044bfd15035");
        assert_eq!(note, "CS_RaytracingResolve");
    }
}
