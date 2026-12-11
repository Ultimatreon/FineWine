//! CLI front end for portable FineWine shader & pipeline-list packs (`.fwpk`).

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Subcommand;
use larp_gpu::shader_pack;

#[derive(Subcommand)]
pub(crate) enum PackCommand {
    /// Export translated SM 6.6 shaders and portable pipeline lists to a `.fwpk` archive.
    Export {
        /// Output `.fwpk` archive file path.
        out: PathBuf,
        /// Include only translated shaders (omit `pipelines/created-*` lists).
        #[arg(long)]
        shaders_only: bool,
    },
    /// Inspect and verify a `.fwpk` archive without touching disk caches.
    Info {
        /// Path to the `.fwpk` archive file.
        pack: PathBuf,
    },
    /// Import a `.fwpk` archive into FineWine's cache directory (`LARP_CACHE_DIR`).
    Import {
        /// Path to the `.fwpk` archive file.
        pack: PathBuf,
        /// Overwrite existing cached files cleanly instead of merging only missing entries.
        #[arg(long)]
        overwrite: bool,
    },
    /// Merge two or more `.fwpk` archives into one deduplicated `.fwpk` pack.
    Merge {
        /// Output `.fwpk` archive file path.
        out: PathBuf,
        /// Input `.fwpk` archives to combine.
        inputs: Vec<PathBuf>,
    },
}

pub(crate) fn run(command: PackCommand) -> Result<()> {
    match command {
        PackCommand::Export { out, shaders_only } => {
            let cfg = larp_core::Config::load()?;
            let stats = shader_pack::export_pack(&cfg.cache_dir, &out, !shaders_only)
                .map_err(anyhow::Error::msg)?;
            let ratio = if stats.raw_bytes > 0 {
                (stats.packed_bytes as f64) * 100.0 / (stats.raw_bytes as f64)
            } else {
                100.0
            };
            println!(
                "exported {} shader entries and {} pipeline list files ({:.1} MiB -> {:.1} MiB, {:.1}%) to {}",
                stats.shader_entries,
                stats.pipeline_files,
                stats.raw_bytes as f64 / 1_048_576.0,
                stats.packed_bytes as f64 / 1_048_576.0,
                ratio,
                out.display()
            );
            Ok(())
        }
        PackCommand::Info { pack } => {
            let summary = shader_pack::inspect_pack(&pack).map_err(anyhow::Error::msg)?;
            println!("pack         {}", pack.display());
            println!("format       FWPK v{} (flags {:#x})", summary.version, summary.flags);
            println!(
                "shaders      {} entries, {} pipeline list files",
                summary.shader_entries, summary.pipeline_files
            );
            println!(
                "size         {:.1} MiB raw -> {:.1} MiB compressed",
                summary.raw_bytes as f64 / 1_048_576.0,
                summary.compressed_bytes as f64 / 1_048_576.0
            );
            println!(
                "build match  {} ({})",
                if summary.matches_current_build { "exact match" } else { "differs (compatible pipeline lists, shaders may re-translate)" },
                summary.build_digest[..8]
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            Ok(())
        }
        PackCommand::Import { pack, overwrite } => {
            let cfg = larp_core::Config::load()?;
            let stats = shader_pack::import_pack(&pack, &cfg.cache_dir, overwrite)
                .map_err(anyhow::Error::msg)?;
            println!(
                "imported {} shaders and {} pipeline list files ({} existing skipped, {:.1} MiB written, build_match={})",
                stats.written_shaders,
                stats.written_pipeline_files,
                stats.skipped_existing,
                stats.written_bytes as f64 / 1_048_576.0,
                stats.matches_current_build
            );
            Ok(())
        }
        PackCommand::Merge { out, inputs } => {
            if inputs.len() < 2 {
                bail!("pass at least two input .fwpk files to merge");
            }
            let stats = shader_pack::merge_packs(&inputs, &out).map_err(anyhow::Error::msg)?;
            println!(
                "merged {} shaders and {} pipeline list files ({:.1} MiB) into {}",
                stats.shader_entries,
                stats.pipeline_files,
                stats.packed_bytes as f64 / 1_048_576.0,
                out.display()
            );
            Ok(())
        }
    }
}
