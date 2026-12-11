//! Portable FineWine shader & pipeline-list packs (`.fwpk`).
//!
//! Exports and imports **driver-independent** translated SM 6.6 DXIL shader
//! cache entries (`shaders/<2-hex>/<62-hex>`, magic `VSH1`) plus portable
//! pipeline discovery records (`pipelines/created-pipelines.bin`,
//! `pipelines/created-shaders.bin`, and `pipelines/quad-pipelines.txt`) so
//! users on NVIDIA, AMD, or Intel GPUs can share pre-translated caches cleanly
//! without shipping driver-specific binary PSO blobs.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"FWPK01\0\0";
const FORMAT_VERSION: u32 = 1;
const FLAG_ZLIB: u32 = 1 << 0;
const FLAG_SHADERS: u32 = 1 << 1;
const FLAG_PIPELINES: u32 = 1 << 2;
const MAX_ENTRIES: usize = 500_000;
const MAX_ENTRY_BYTES: usize = 256 << 20;

const CREATED_PIPELINES: &str = "created-pipelines.bin";
const CREATED_SHADERS: &str = "created-shaders.bin";
const QUAD_PIPELINES: &str = "quad-pipelines.txt";

/// Classification of an entry inside a `.fwpk` pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum EntryKind {
    Shader = 0,
    CreatedPipelines = 1,
    CreatedShaders = 2,
    QuadPipelines = 3,
}

impl EntryKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Shader),
            1 => Some(Self::CreatedPipelines),
            2 => Some(Self::CreatedShaders),
            3 => Some(Self::QuadPipelines),
            _ => None,
        }
    }

    fn validate_payload(self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Err(format!("entry '{name}' is empty"));
        }
        match self {
            Self::Shader => {
                if bytes.len() < 8 || &bytes[..4] != b"VSH1" {
                    return Err(format!("shader entry '{name}' has invalid VSH1 header"));
                }
            }
            Self::CreatedPipelines => {
                if bytes.len() < 8 || &bytes[..8] != b"VICPSOS1" {
                    return Err(format!("'{name}' has invalid VICPSOS1 header"));
                }
            }
            Self::CreatedShaders => {
                if bytes.len() < 8 || &bytes[..8] != b"VICPSHD1" {
                    return Err(format!("'{name}' has invalid VICPSHD1 header"));
                }
            }
            Self::QuadPipelines => {
                if std::str::from_utf8(bytes).is_err() {
                    return Err(format!("'{name}' is not valid UTF-8"));
                }
            }
        }
        Ok(())
    }
}

/// Statistics returned after exporting or merging a `.fwpk` archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackStats {
    pub shader_entries: usize,
    pub pipeline_files: usize,
    pub raw_bytes: u64,
    pub packed_bytes: u64,
}

/// Metadata summary returned by [`inspect_pack`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackSummary {
    pub version: u32,
    pub flags: u32,
    pub build_digest: [u8; 32],
    pub matches_current_build: bool,
    pub shader_entries: usize,
    pub pipeline_files: usize,
    pub raw_bytes: u64,
    pub compressed_bytes: u64,
}

/// Statistics returned after importing a `.fwpk` archive into a cache directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportStats {
    pub written_shaders: usize,
    pub skipped_existing: usize,
    pub written_pipeline_files: usize,
    pub written_bytes: u64,
    pub matches_current_build: bool,
}

/// Exports translated shader entries (`<cache_dir>/shaders`) and optional
/// portable pipeline creation lists (`<cache_dir>/pipelines/created-*`) into
/// `out_path` atomically.
pub fn export_pack(
    cache_dir: &Path,
    out_path: &Path,
    include_pipelines: bool,
) -> Result<PackStats, String> {
    let entries = collect_cache_entries(cache_dir, include_pipelines)?;
    let build_digest = crate::shader_cache::current_build_digest();
    write_pack(out_path, &build_digest, entries)
}

/// Validates and inspects a `.fwpk` archive without writing to disk.
pub fn inspect_pack(pack_path: &Path) -> Result<PackSummary, String> {
    let file = File::open(pack_path)
        .map_err(|e| format!("opening pack '{}': {e}", pack_path.display()))?;
    let mut reader = BufReader::new(file);
    let (version, flags, build_digest, count) = read_header(&mut reader)?;
    let mut shader_entries = 0usize;
    let mut pipeline_files = 0usize;
    let mut raw_bytes = 0u64;
    let mut compressed_bytes = 0u64;

    for _ in 0..count {
        let rec = read_entry(&mut reader, (flags & FLAG_ZLIB) != 0)?;
        raw_bytes = raw_bytes.saturating_add(rec.raw.len() as u64);
        compressed_bytes = compressed_bytes.saturating_add(rec.compressed_len as u64);
        match rec.kind {
            EntryKind::Shader => shader_entries += 1,
            EntryKind::CreatedPipelines
            | EntryKind::CreatedShaders
            | EntryKind::QuadPipelines => pipeline_files += 1,
        }
    }

    Ok(PackSummary {
        version,
        flags,
        build_digest,
        matches_current_build: build_digest == crate::shader_cache::current_build_digest(),
        shader_entries,
        pipeline_files,
        raw_bytes,
        compressed_bytes,
    })
}

/// Verifies every entry in `pack_path` and imports it into `cache_dir`
/// atomically. Existing entries are preserved unless `overwrite` is `true`.
pub fn import_pack(
    pack_path: &Path,
    cache_dir: &Path,
    overwrite: bool,
) -> Result<ImportStats, String> {
    larp_core::ensure_outside_repo(cache_dir).map_err(|e| format!("{e:#}"))?;
    let file = File::open(pack_path)
        .map_err(|e| format!("opening pack '{}': {e}", pack_path.display()))?;
    let mut reader = BufReader::new(file);
    let (_, flags, build_digest, count) = read_header(&mut reader)?;

    let mut stats = ImportStats {
        written_shaders: 0,
        skipped_existing: 0,
        written_pipeline_files: 0,
        written_bytes: 0,
        matches_current_build: build_digest == crate::shader_cache::current_build_digest(),
    };

    for _ in 0..count {
        let rec = read_entry(&mut reader, (flags & FLAG_ZLIB) != 0)?;
        let rel = validated_rel_path(rec.kind, &rec.name)?;
        let dst = cache_dir.join(rel);
        let should_write = match rec.kind {
            EntryKind::Shader => overwrite || !dst.is_file(),
            EntryKind::QuadPipelines => overwrite || !dst.is_file(),
            EntryKind::CreatedPipelines | EntryKind::CreatedShaders => {
                overwrite || !dst.is_file() || fs::metadata(&dst).map_or(0, |m| m.len()) < rec.raw.len() as u64
            }
        };
        if !should_write {
            stats.skipped_existing += 1;
            continue;
        }
        write_atomic(&dst, &rec.raw)?;
        stats.written_bytes = stats.written_bytes.saturating_add(rec.raw.len() as u64);
        match rec.kind {
            EntryKind::Shader => stats.written_shaders += 1,
            EntryKind::CreatedPipelines
            | EntryKind::CreatedShaders
            | EntryKind::QuadPipelines => stats.written_pipeline_files += 1,
        }
    }

    Ok(stats)
}

/// Merges multiple `.fwpk` files into `out_path`, keeping distinct entries once
/// and keeping the largest valid snapshot for pipeline metadata files.
pub fn merge_packs(inputs: &[PathBuf], out_path: &Path) -> Result<PackStats, String> {
    if inputs.is_empty() {
        return Err("no input .fwpk files given".to_owned());
    }
    let mut merged: BTreeMap<(EntryKind, String), Vec<u8>> = BTreeMap::new();
    let mut digest = None;

    for path in inputs {
        let file =
            File::open(path).map_err(|e| format!("opening pack '{}': {e}", path.display()))?;
        let mut reader = BufReader::new(file);
        let (_, flags, build_digest, count) = read_header(&mut reader)?;
        digest.get_or_insert(build_digest);
        for _ in 0..count {
            let rec = read_entry(&mut reader, (flags & FLAG_ZLIB) != 0)?;
            let replace = match merged.get(&(rec.kind, rec.name.clone())) {
                None => true,
                Some(prev) => {
                    matches!(
                        rec.kind,
                        EntryKind::CreatedPipelines
                            | EntryKind::CreatedShaders
                            | EntryKind::QuadPipelines
                    ) && rec.raw.len() > prev.len()
                }
            };
            if replace {
                merged.insert((rec.kind, rec.name), rec.raw);
            }
        }
    }

    let entries = merged
        .into_iter()
        .map(|((kind, name), raw)| (kind, name, raw))
        .collect();
    let build_digest = digest.unwrap_or_else(crate::shader_cache::current_build_digest);
    write_pack(out_path, &build_digest, entries)
}

fn collect_cache_entries(
    cache_dir: &Path,
    include_pipelines: bool,
) -> Result<Vec<(EntryKind, String, Vec<u8>)>, String> {
    let mut entries = Vec::new();
    let shaders_dir = cache_dir.join("shaders");
    if shaders_dir.is_dir() {
        let mut buckets: Vec<_> = fs::read_dir(&shaders_dir)
            .map_err(|e| format!("reading '{}': {e}", shaders_dir.display()))?
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .collect();
        buckets.sort_by_key(|e| e.file_name());

        for bucket in buckets {
            let bucket_name = bucket.file_name().to_string_lossy().into_owned();
            if bucket_name.len() != 2 || !bucket_name.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let mut items: Vec<_> = fs::read_dir(bucket.path())
                .map_err(|e| format!("reading '{}': {e}", bucket.path().display()))?
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .collect();
            items.sort_by_key(|e| e.file_name());
            for item in items {
                let file_name = item.file_name().to_string_lossy().into_owned();
                if file_name.starts_with('.') || !file_name.bytes().all(|b| b.is_ascii_hexdigit()) {
                    continue;
                }
                let raw = fs::read(item.path())
                    .map_err(|e| format!("reading '{}': {e}", item.path().display()))?;
                let rel = format!("shaders/{bucket_name}/{file_name}");
                if EntryKind::Shader.validate_payload(&rel, &raw).is_ok() {
                    entries.push((EntryKind::Shader, rel, raw));
                }
            }
        }
    }

    if include_pipelines {
        let pipes_dir = cache_dir.join("pipelines");
        for (kind, file) in [
            (EntryKind::CreatedPipelines, CREATED_PIPELINES),
            (EntryKind::CreatedShaders, CREATED_SHADERS),
            (EntryKind::QuadPipelines, QUAD_PIPELINES),
        ] {
            let src = pipes_dir.join(file);
            if src.is_file() {
                let raw = fs::read(&src)
                    .map_err(|e| format!("reading '{}': {e}", src.display()))?;
                let rel = format!("pipelines/{file}");
                if kind.validate_payload(&rel, &raw).is_ok() {
                    entries.push((kind, rel, raw));
                }
            }
        }
    }

    if entries.is_empty() {
        return Err(format!(
            "no valid FineWine shader cache entries found in '{}'",
            cache_dir.display()
        ));
    }
    Ok(entries)
}

fn validated_rel_path(kind: EntryKind, name: &str) -> Result<PathBuf, String> {
    if name.contains('\\') || name.contains("..") || name.starts_with('/') {
        return Err(format!("unsafe archive path '{name}'"));
    }
    match kind {
        EntryKind::Shader => {
            let mut parts = name.split('/');
            let Some("shaders") = parts.next() else {
                return Err(format!("invalid shader path '{name}'"));
            };
            let Some(bucket) = parts.next() else {
                return Err(format!("invalid shader bucket '{name}'"));
            };
            let Some(leaf) = parts.next() else {
                return Err(format!("invalid shader leaf '{name}'"));
            };
            if parts.next().is_some()
                || bucket.len() != 2
                || !bucket.bytes().all(|b| b.is_ascii_hexdigit())
                || leaf.len() < 16
                || !leaf.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(format!("malformed shader path '{name}'"));
            }
            Ok(Path::new("shaders").join(bucket).join(leaf))
        }
        EntryKind::CreatedPipelines => (name == format!("pipelines/{CREATED_PIPELINES}"))
            .then(|| Path::new("pipelines").join(CREATED_PIPELINES))
            .ok_or_else(|| format!("unexpected pipeline path '{name}'")),
        EntryKind::CreatedShaders => (name == format!("pipelines/{CREATED_SHADERS}"))
            .then(|| Path::new("pipelines").join(CREATED_SHADERS))
            .ok_or_else(|| format!("unexpected pipeline shaders path '{name}'")),
        EntryKind::QuadPipelines => (name == format!("pipelines/{QUAD_PIPELINES}"))
            .then(|| Path::new("pipelines").join(QUAD_PIPELINES))
            .ok_or_else(|| format!("unexpected quad pipelines path '{name}'")),
    }
}

fn write_pack(
    out_path: &Path,
    build_digest: &[u8; 32],
    entries: Vec<(EntryKind, String, Vec<u8>)>,
) -> Result<PackStats, String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!("too many entries ({} > {MAX_ENTRIES})", entries.len()));
    }
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("creating '{}': {e}", parent.display()))?;
    }

    let mut seen = HashSet::with_capacity(entries.len());
    let mut flags = FLAG_ZLIB;
    let mut shader_entries = 0usize;
    let mut pipeline_files = 0usize;
    let mut raw_bytes = 0u64;
    for (kind, name, raw) in &entries {
        validated_rel_path(*kind, name)?;
        kind.validate_payload(name, raw)?;
        if raw.len() > MAX_ENTRY_BYTES {
            return Err(format!("entry '{name}' exceeds max entry size"));
        }
        if !seen.insert((*kind, name.as_str())) {
            return Err(format!("duplicate entry '{name}'"));
        }
        match kind {
            EntryKind::Shader => {
                flags |= FLAG_SHADERS;
                shader_entries += 1;
            }
            EntryKind::CreatedPipelines
            | EntryKind::CreatedShaders
            | EntryKind::QuadPipelines => {
                flags |= FLAG_PIPELINES;
                pipeline_files += 1;
            }
        }
        raw_bytes = raw_bytes.saturating_add(raw.len() as u64);
    }

    let tmp_path = out_path.with_extension(format!("fwpk.{}.tmp", std::process::id()));
    let write_res = (|| -> Result<u64, String> {
        let f = File::create(&tmp_path)
            .map_err(|e| format!("creating '{}': {e}", tmp_path.display()))?;
        let mut w = BufWriter::new(f);
        w.write_all(MAGIC).map_err(|e| e.to_string())?;
        w.write_all(&FORMAT_VERSION.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&flags.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(build_digest).map_err(|e| e.to_string())?;
        w.write_all(&(entries.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;

        let mut comp_buf = Vec::new();
        for (kind, name, raw) in entries {
            let name_bytes = name.as_bytes();
            let name_len = u16::try_from(name_bytes.len())
                .map_err(|_| format!("entry path too long: '{name}'"))?;
            let bound = zlib_rs::compress_bound(raw.len());
            if comp_buf.len() < bound {
                comp_buf.resize(bound, 0);
            }
            let (compressed, rc) =
                zlib_rs::compress_slice(&mut comp_buf, &raw, zlib_rs::DeflateConfig::new(6));
            if rc != zlib_rs::ReturnCode::Ok {
                return Err(format!("zlib compression failed for '{name}': {rc:?}"));
            }
            let digest = blake3::hash(&raw);
            w.write_all(&[kind as u8]).map_err(|e| e.to_string())?;
            w.write_all(&name_len.to_le_bytes()).map_err(|e| e.to_string())?;
            w.write_all(name_bytes).map_err(|e| e.to_string())?;
            w.write_all(&(raw.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
            w.write_all(&(compressed.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
            w.write_all(digest.as_bytes()).map_err(|e| e.to_string())?;
            w.write_all(compressed).map_err(|e| e.to_string())?;
        }
        w.flush().map_err(|e| e.to_string())?;
        let len = w.get_ref().metadata().map_err(|e| e.to_string())?.len();
        drop(w);
        fs::rename(&tmp_path, out_path)
            .map_err(|e| format!("renaming pack '{}': {e}", out_path.display()))?;
        Ok(len)
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    let packed_bytes = write_res?;
    Ok(PackStats {
        shader_entries,
        pipeline_files,
        raw_bytes,
        packed_bytes,
    })
}

fn read_header(reader: &mut impl Read) -> Result<(u32, u32, [u8; 32], usize), String> {
    let mut hdr = [0u8; 8 + 4 + 4 + 32 + 4];
    reader.read_exact(&mut hdr).map_err(|e| format!("reading pack header: {e}"))?;
    if &hdr[..8] != MAGIC {
        return Err("not a FineWine .fwpk shader pack (invalid magic)".to_owned());
    }
    let version = u32::from_le_bytes(hdr[8..12].try_into().unwrap());
    if version != FORMAT_VERSION {
        return Err(format!("unsupported .fwpk version {version} (expected {FORMAT_VERSION})"));
    }
    let flags = u32::from_le_bytes(hdr[12..16].try_into().unwrap());
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&hdr[16..48]);
    let count = u32::from_le_bytes(hdr[48..52].try_into().unwrap()) as usize;
    if count > MAX_ENTRIES {
        return Err(format!("pack entry count {count} exceeds limit {MAX_ENTRIES}"));
    }
    Ok((version, flags, digest, count))
}

struct ReadEntry {
    kind: EntryKind,
    name: String,
    raw: Vec<u8>,
    compressed_len: usize,
}

fn read_entry(reader: &mut impl Read, zlib: bool) -> Result<ReadEntry, String> {
    let mut tag = [0u8; 3];
    reader.read_exact(&mut tag).map_err(|e| format!("reading entry tag: {e}"))?;
    let kind = EntryKind::from_u8(tag[0])
        .ok_or_else(|| format!("unknown entry kind {}", tag[0]))?;
    let name_len = u16::from_le_bytes([tag[1], tag[2]]) as usize;
    if name_len == 0 || name_len > 1024 {
        return Err(format!("invalid entry name length {name_len}"));
    }
    let mut name_buf = vec![0u8; name_len];
    reader.read_exact(&mut name_buf).map_err(|e| format!("reading entry name: {e}"))?;
    let name = String::from_utf8(name_buf).map_err(|_| "non-UTF-8 entry name".to_owned())?;
    validated_rel_path(kind, &name)?;

    let mut meta = [0u8; 4 + 4 + 32];
    reader.read_exact(&mut meta).map_err(|e| format!("reading entry metadata: {e}"))?;
    let raw_len = u32::from_le_bytes(meta[0..4].try_into().unwrap()) as usize;
    let comp_len = u32::from_le_bytes(meta[4..8].try_into().unwrap()) as usize;
    if raw_len == 0 || raw_len > MAX_ENTRY_BYTES || comp_len > MAX_ENTRY_BYTES {
        return Err(format!("entry '{name}' exceeds size bounds"));
    }
    let expected_digest = &meta[8..40];

    let mut comp = vec![0u8; comp_len];
    reader.read_exact(&mut comp).map_err(|e| format!("reading payload for '{name}': {e}"))?;
    let raw = if zlib {
        inflate_exact(&comp, raw_len, &name)?
    } else {
        if comp.len() != raw_len {
            return Err(format!("uncompressed size mismatch for '{name}'"));
        }
        comp
    };

    if blake3::hash(&raw).as_bytes() != expected_digest {
        return Err(format!("BLAKE3 digest mismatch on entry '{name}'"));
    }
    kind.validate_payload(&name, &raw)?;
    Ok(ReadEntry {
        kind,
        name,
        raw,
        compressed_len: comp_len,
    })
}

fn inflate_exact(comp: &[u8], raw_len: usize, name: &str) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; raw_len];
    let mut state = zlib_rs::Inflate::new(true, 15);
    let mut in_pos = 0usize;
    let mut out_pos = 0usize;
    loop {
        if out_pos == raw_len {
            let mut extra = [0u8; 1];
            let status = state
                .decompress(
                    &comp[in_pos..],
                    &mut extra,
                    zlib_rs::InflateFlush::NoFlush,
                )
                .map_err(|e| format!("zlib inflate error on '{name}': {e:?}"))?;
            if status == zlib_rs::Status::StreamEnd && state.total_out() as usize == raw_len {
                return Ok(out);
            }
            return Err(format!("zlib stream trailing data on '{name}'"));
        }
        let status = state
            .decompress(
                &comp[in_pos..],
                &mut out[out_pos..],
                zlib_rs::InflateFlush::NoFlush,
            )
            .map_err(|e| format!("zlib inflate error on '{name}': {e:?}"))?;
        let next_in = state.total_in() as usize;
        let next_out = state.total_out() as usize;
        match status {
            zlib_rs::Status::StreamEnd => {
                if next_out != raw_len {
                    return Err(format!(
                        "inflated size mismatch for '{name}': expected {raw_len}, got {next_out}"
                    ));
                }
                return Ok(out);
            }
            zlib_rs::Status::Ok if next_in != in_pos || next_out != out_pos => {
                in_pos = next_in;
                out_pos = next_out;
            }
            other => {
                return Err(format!(
                    "zlib stream truncated or corrupt on '{name}': {other:?}"
                ));
            }
        }
    }
}

fn write_atomic(dst: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("creating '{}': {e}", parent.display()))?;
    }
    let tmp = dst.with_extension(format!("part.{}.tmp", std::process::id()));
    let write_res = fs::write(&tmp, bytes)
        .and_then(|()| fs::rename(&tmp, dst))
        .map_err(|e| format!("writing '{}': {e}", dst.display()));
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_fake_cache(root: &Path, hex_suffix: &str, dxil_payload: &[u8], with_pipes: bool) {
        let mut vsh = b"VSH1".to_vec();
        vsh.extend_from_slice(&0u32.to_le_bytes());
        vsh.extend_from_slice(dxil_payload);
        let dir = root.join("shaders").join(&hex_suffix[..2]);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(&hex_suffix[2..]), vsh).unwrap();

        if with_pipes {
            let pdir = root.join("pipelines");
            fs::create_dir_all(&pdir).unwrap();
            let mut psos = b"VICPSOS1".to_vec();
            psos.extend_from_slice(b"\x01\x02\x03\x04");
            fs::write(pdir.join(CREATED_PIPELINES), psos).unwrap();
            let mut shd = b"VICPSHD1".to_vec();
            shd.extend_from_slice(b"\x05\x06\x07\x08");
            fs::write(pdir.join(CREATED_SHADERS), shd).unwrap();
            fs::write(pdir.join(QUAD_PIPELINES), b"0123456789abcdef0123456789abcdef\n").unwrap();
        }
    }

    #[test]
    fn roundtrip_export_inspect_import_and_merge() {
        let tmp = std::env::temp_dir().join(format!("fw-pack-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cache_a = tmp.join("cache_a");
        let cache_b = tmp.join("cache_b");
        let cache_out = tmp.join("cache_out");
        let pack_a = tmp.join("a.fwpk");
        let pack_b = tmp.join("b.fwpk");
        let pack_merged = tmp.join("merged.fwpk");

        let hash_a = "ab".repeat(32);
        let hash_b = "cd".repeat(32);
        make_fake_cache(&cache_a, &hash_a, &[9u8; 512], true);
        make_fake_cache(&cache_b, &hash_b, &[7u8; 512], false);

        let stats_a = export_pack(&cache_a, &pack_a, true).unwrap();
        assert_eq!(stats_a.shader_entries, 1);
        assert_eq!(stats_a.pipeline_files, 3);
        assert!(stats_a.packed_bytes < stats_a.raw_bytes, "zlib should compress repetitive payload");

        let stats_b = export_pack(&cache_b, &pack_b, false).unwrap();
        assert_eq!(stats_b.shader_entries, 1);
        assert_eq!(stats_b.pipeline_files, 0);

        let summary = inspect_pack(&pack_a).unwrap();
        assert_eq!(summary.shader_entries, 1);
        assert_eq!(summary.pipeline_files, 3);
        assert!(summary.matches_current_build);

        merge_packs(&[pack_a.clone(), pack_b.clone()], &pack_merged).unwrap();
        let merged_summary = inspect_pack(&pack_merged).unwrap();
        assert_eq!(merged_summary.shader_entries, 2);
        assert_eq!(merged_summary.pipeline_files, 3);

        let imported = import_pack(&pack_merged, &cache_out, false).unwrap();
        assert_eq!(imported.written_shaders, 2);
        assert_eq!(imported.written_pipeline_files, 3);
        assert!(cache_out.join("shaders").join(&hash_a[..2]).join(&hash_a[2..]).is_file());
        assert!(cache_out.join("shaders").join(&hash_b[..2]).join(&hash_b[2..]).is_file());
        assert!(cache_out.join("pipelines").join(CREATED_PIPELINES).is_file());

        // Re-importing with overwrite = false preserves existing files.
        let second = import_pack(&pack_merged, &cache_out, false).unwrap();
        assert_eq!(second.written_shaders, 0);
        assert_eq!(second.skipped_existing, 5);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_path_traversal_and_corrupted_digest() {
        assert!(validated_rel_path(EntryKind::Shader, "../evil").is_err());
        assert!(validated_rel_path(EntryKind::Shader, "shaders/ab/nothex").is_err());
        assert!(validated_rel_path(EntryKind::CreatedPipelines, "pipelines/../x").is_err());
        assert!(EntryKind::Shader.validate_payload("shaders/ab/0123456789abcdef", b"BAD!1234").is_err());
    }
}
