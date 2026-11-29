use clap::{Args, Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "appimgr")]
#[command(about = "Fast terminal AppImage manager and updater for Linux", long_about = None)]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Keep common one-argument workflows concise while delegating to the normal
/// subcommands, so every route has identical behavior.
pub fn normalize_args(mut args: Vec<OsString>) -> Vec<OsString> {
    let Some(first_arg) = args.get(1) else {
        return args;
    };

    match first_arg.to_str() {
        Some("--list") => {
            args[1] = OsString::from("list");
            return args;
        }
        Some("--uninstall") => {
            args[1] = OsString::from("uninstall");
            return args;
        }
        _ => {}
    }

    let path = PathBuf::from(first_arg);
    if !first_arg.to_string_lossy().starts_with('-') && path.is_file() {
        args.insert(1, OsString::from("install"));
    }
    args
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

    /// Re-extract metadata, icon, and desktop integration for an installed AppImage
    Repair(RepairArgs),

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
pub struct RepairArgs {
    /// Application slug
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

#[cfg(test)]
mod tests {
    use super::{Cli, Commands, normalize_args};
    use clap::Parser;
    use std::ffi::OsString;

    #[test]
    fn existing_file_becomes_install_command() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let args = normalize_args(vec![
            OsString::from("appimgr"),
            file.path().as_os_str().to_os_string(),
            OsString::from("--silent"),
        ]);
        assert_eq!(args[1], "install");
        assert_eq!(args[2], file.path().as_os_str());

        let parsed = Cli::try_parse_from(args).unwrap();
        assert!(matches!(parsed.command, Some(Commands::Install(_))));
    }

    #[test]
    fn known_command_is_left_unchanged() {
        let args = normalize_args(vec![OsString::from("appimgr"), OsString::from("list")]);
        assert_eq!(args[1], "list");
    }

    #[test]
    fn quick_flags_become_subcommands() {
        let list = normalize_args(vec![OsString::from("appimgr"), OsString::from("--list")]);
        assert_eq!(list[1], "list");

        let uninstall = normalize_args(vec![
            OsString::from("appimgr"),
            OsString::from("--uninstall"),
            OsString::from("--purge"),
            OsString::from("--yes"),
        ]);
        assert_eq!(uninstall[1], "uninstall");
        assert_eq!(uninstall[2], "--purge");
    }
}
