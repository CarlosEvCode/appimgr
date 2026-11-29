use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "appimgr")]
#[command(about = "Fast terminal AppImage manager and updater for Linux", long_about = None)]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Install and integrate an AppImage
    Install(InstallArgs),

    /// Check for updates and download latest versions
    Update(UpdateArgs),

    /// Check for updates without downloading
    Check(CheckArgs),

    /// List all installed AppImages
    List(ListArgs),

    /// Auto-discover unmanaged AppImages across common directories
    Scan(ScanArgs),

    /// Show detailed info for an installed AppImage
    Info(InfoArgs),

    /// Inspect an AppImage file without installing
    Inspect(InspectArgs),

    /// Remove an installed AppImage and its desktop integration
    Remove(RemoveArgs),

    /// Rollback an application to its previous version (.bak)
    Rollback(RollbackArgs),

    /// Remove appimgr itself; --purge also removes every managed AppImage
    Uninstall(UninstallArgs),
}

#[derive(Debug, Args)]
pub struct InstallArgs {
    /// Path to .AppImage file
    pub file: PathBuf,

    /// Custom name override
    #[arg(long)]
    pub name: Option<String>,

    /// Custom slug override
    #[arg(long)]
    pub slug: Option<String>,

    /// GitHub repository (owner/repo) for fallback updates
    #[arg(long)]
    pub github_repo: Option<String>,

    /// Extra launch arguments (e.g. "--ozone-platform-hint=auto")
    #[arg(long = "exec-args")]
    pub exec_args: Option<String>,

    /// Enable Bubblewrap sandbox isolation
    #[arg(long)]
    pub sandbox: bool,

    /// Silent output
    #[arg(long)]
    pub silent: bool,
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Specific application slug to update (or all if omitted and --all is passed)
    pub slug: Option<String>,

    /// Update all installed applications
    #[arg(long)]
    pub all: bool,
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Specific application slug to check (or all if omitted)
    pub slug: Option<String>,

    /// Output results in machine-readable JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ListArgs {
    /// Output results in machine-readable JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Output results in machine-readable JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InfoArgs {
    /// Application slug
    pub slug: String,

    /// Output results in machine-readable JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InspectArgs {
    /// Path to .AppImage file
    pub file: PathBuf,

    /// Output in JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// Application slug to remove
    pub slug: String,
}

#[derive(Debug, Args)]
pub struct RollbackArgs {
    /// Application slug to rollback
    pub slug: String,
}

#[derive(Debug, Args)]
pub struct UninstallArgs {
    /// Remove managed AppImages, desktop entries, wrappers, icons, and registry data
    #[arg(long)]
    pub purge: bool,

    /// Confirm the destructive --purge operation
    #[arg(long, requires = "purge")]
    pub yes: bool,
}
