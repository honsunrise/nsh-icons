pub mod adapters;
pub(crate) mod css;
pub mod css_pose;
pub mod deterministic_gzip;
pub mod fetch;
pub mod generate;
pub mod generator;
pub mod license_file;
pub mod reproduce;
pub mod shard_verify;
pub mod sources;
pub mod sync_nshm;
pub mod unpack;

use std::path::{Path, PathBuf};

pub fn default_repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(&manifest_dir)
        .to_path_buf()
}

pub fn dispatch(args: &[String], project_root: &Path) -> Result<(), String> {
    let Some((sub, rest)) = args.split_first() else {
        print_help();
        return Ok(());
    };
    match sub.as_str() {
        "fetch" => fetch::run_cli(rest, project_root),
        "generate" => generate::run_cli(rest, project_root),
        "reproduce" => reproduce::run_cli(rest),
        "sync-nshm" => sync_nshm::run_cli(rest, project_root),
        "unpack" => unpack::run_cli(rest),
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown collections subcommand: {other}")),
    }
}

fn print_help() {
    println!(
        "Usage: collections <fetch|generate|reproduce|sync-nshm|unpack> [options]"
    );
}
