//! `heelonbackup backup`

use crate::config::Config;
use crate::error::Result;
use crate::service::{self, Exit};
use clap::Args;
use std::path::PathBuf;

#[derive(Args, Debug)]
pub struct BackupArgs {
    /// Files or folders to back up instead of the configured sources
    pub paths: Vec<PathBuf>,

    /// Back up only the configured sealed archives, not ordinary sources
    #[arg(long, conflicts_with = "paths")]
    pub sealed_only: bool,

    /// Scan without connecting to the NAS or transferring files
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// With --dry-run: print every file that would be backed up
    #[arg(short, long, requires = "dry_run")]
    pub list: bool,

    /// Number of parallel SMB sessions for this backup (overrides backup.workers)
    #[arg(short = 'w', long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..=16))]
    pub workers: Option<u16>,

    /// Maximum file size in bytes, 0 = unlimited (overrides backup.max_file_size)
    #[arg(long, value_name = "BYTES", value_parser = clap::value_parser!(u64))]
    pub max_file_size: Option<u64>,

    /// Extra exclude pattern (glob), appended to backup.excludes; repeatable
    #[arg(short = 'e', long, value_name = "PATTERN")]
    pub exclude: Vec<String>,

    /// Reuse the unchanged files of the previous backup (overrides backup.incremental)
    #[arg(long, conflicts_with = "full")]
    pub incremental: bool,

    /// Transfer every file, even unchanged ones (overrides backup.incremental)
    #[arg(long)]
    pub full: bool,
}

impl From<BackupArgs> for service::backup::BackupRequest {
    fn from(args: BackupArgs) -> Self {
        Self {
            paths: args.paths,
            dry_run: args.dry_run,
            list: args.list,
            workers: args.workers.map(usize::from),
            max_file_size: args.max_file_size,
            excludes: (!args.exclude.is_empty()).then_some(args.exclude),
            incremental: if args.incremental {
                Some(true)
            } else if args.full {
                Some(false)
            } else {
                None
            },
        }
    }
}

/// The CLI only parses the arguments; the orchestration lives in `service::backup`
pub async fn run(config: &Config, args: BackupArgs) -> Result<Exit> {
    let sealed_only = args.sealed_only;
    let mut request: service::backup::BackupRequest = args.into();
    if sealed_only {
        request.paths = service::seal::backup_request(config, request.dry_run)?.paths;
    }
    service::backup::run(config, request).await
}
