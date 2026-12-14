//! Platform discovery without launching clients. Windows Store applications
//! require package activation and are not inferred from executable aliases.
use std::path::Path;
#[cfg(any(windows, test))]
use std::path::PathBuf;

#[cfg(any(windows, test))]
pub(crate) fn windows_cli_candidates(
    home: &Path,
    appdata: Option<&Path>,
    path_dirs: &[PathBuf],
) -> Vec<PathBuf> {
    let mut dirs = vec![home.join(".local/bin"), home.join(".npm-global/bin")];
    if let Some(appdata) = appdata {
        dirs.push(appdata.join("npm"));
    }
    dirs.extend_from_slice(path_dirs);
    dirs.iter()
        .flat_map(|dir| [dir.join("claude.exe"), dir.join("claude.cmd")])
        .collect()
}

#[cfg(any(windows, test))]
pub(crate) fn windows_desktop_executable(app: &str, local: &Path) -> Option<PathBuf> {
    let names: &[&str] = match app {
        "claude-desktop" => &["Claude"],
        // Current Codex desktop is distributed as ChatGPT.exe; older builds
        // used a standalone Codex.exe package.
        "codex" => &["Codex", "ChatGPT"],
        _ => return None,
    };
    for name in names {
        let roots = [local.join("Programs").join(name), local.join(name)];
        for root in &roots {
            let exe = root.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
            let mut versions: Vec<_> = std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let filename = entry.file_name();
                    let version = filename.to_str()?.strip_prefix("app-")?;
                    let numbers = version
                        .split('.')
                        .map(str::parse::<u64>)
                        .collect::<Result<Vec<_>, _>>()
                        .ok()?;
                    let exe = entry.path().join(format!("{name}.exe"));
                    exe.is_file().then_some((numbers, exe))
                })
                .collect();
            versions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            if let Some((_, exe)) = versions.into_iter().next() {
                return Some(exe);
            }
        }
    }
    None
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartAppEntry {
    pub name: String,
    pub app_id: String,
}

#[cfg(any(windows, test))]
pub(crate) fn parse_windows_start_apps(output: &str) -> Vec<StartAppEntry> {
    output
        .lines()
        .filter_map(|line| {
            let (name, app_id) = line.split_once('\t')?;
            let name = name.trim();
            let app_id = app_id.trim();
            (!name.is_empty() && !app_id.is_empty()).then(|| StartAppEntry {
                name: name.to_string(),
                app_id: app_id.to_string(),
            })
        })
        .collect()
}

#[cfg(any(windows, test))]
pub(crate) fn find_windows_store_app_id(app: &str, output: &str) -> Option<String> {
    // Display names and package-name fragments are not publisher identities.
    // Only the Codex AUMID verified from the user's installed Store package is
    // supported; Claude Store activation needs a verified identity before use.
    let verified_id = match app {
        "codex" => "OpenAI.Codex_2p2nqsd0c76g0!App",
        _ => return None,
    };
    parse_windows_start_apps(output)
        .into_iter()
        .find_map(|entry| (entry.app_id == verified_id).then_some(entry.app_id))
}

#[cfg(any(windows, test))]
pub(crate) fn tasklist_contains(output: &str, image: &str) -> bool {
    output.lines().any(|line| {
        line.strip_prefix('"')
            .and_then(|line| line.split_once("\",\""))
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case(image))
    })
}

#[cfg(any(windows, test))]
pub(crate) fn windows_launch_command(
    executable: &Path,
    directory: Option<&Path>,
) -> std::process::Command {
    // Rust's Windows backend already detects .cmd/.bat and supplies cmd.exe's
    // batch-specific quoting. Wrapping it ourselves with .arg(path) would use
    // ordinary argv quoting, which cannot protect paths containing shell syntax.
    let mut command = std::process::Command::new(executable);
    if let Some(directory) = directory {
        command.current_dir(directory);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x00000010); // CREATE_NEW_CONSOLE
        }
    }
    command
}

#[cfg(any(windows, test))]
pub(crate) fn windows_codex_launch_command(
    executable: &Path,
    config_home: &Path,
) -> std::process::Command {
    let mut command = windows_launch_command(executable, None);
    command.env("CODEX_HOME", config_home);
    command
}

#[cfg(any(not(windows), test))]
pub(crate) fn macos_codex_launch_command(
    bundle: &Path,
    config_home: &Path,
) -> std::process::Command {
    let mut command = std::process::Command::new("/usr/bin/open");
    // LaunchServices starts GUI apps independently of open's process
    // environment. Pass the selected directory to the application explicitly.
    // Do not use -n: execute_launch must first handle an existing client safely.
    let mut home = std::ffi::OsString::from("CODEX_HOME=");
    home.push(config_home);
    command.arg("--env").arg(home).arg(bundle);
    command
}

/// Explorer may reuse an existing process and cannot promise per-launch env.
/// Refuse a directory mismatch rather than marking the wrong client as ready.
#[cfg(any(windows, test))]
pub(crate) fn codex_store_home_supported(
    selected: &Path,
    default_home: &Path,
    inherited: Option<&std::ffi::OsStr>,
) -> bool {
    let same = |left: &Path, right: &Path| {
        if cfg!(windows) {
            left.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(
                    right
                        .to_string_lossy()
                        .replace('/', "\\")
                        .trim_end_matches('\\'),
                )
        } else {
            left == right
        }
    };
    if !same(selected, default_home) {
        return false;
    }
    inherited
        .filter(|raw| !raw.to_string_lossy().trim().is_empty())
        .is_none_or(|raw| {
            let path = PathBuf::from(raw.to_string_lossy().trim());
            path.is_absolute() && same(&path, selected)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn macos_codex_launch_passes_selected_home_to_the_app_without_a_new_instance() {
        let bundle = Path::new("/Applications/Codex Desktop.app");
        let home = Path::new("/Users/fixture/公司配置 'custom'=1");
        let command = macos_codex_launch_command(bundle, home);
        assert_eq!(command.get_program(), "/usr/bin/open");
        let mut expected_home = std::ffi::OsString::from("CODEX_HOME=");
        expected_home.push(home);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("--env"), expected_home.as_os_str(), bundle.as_os_str()],
            "LaunchServices needs an explicit app environment; open's own environment is insufficient"
        );
    }

    #[test]
    fn codex_launch_pins_config_home_and_store_rejects_ambiguous_directories() {
        let home = std::env::temp_dir().join("fixture-codex-home");
        let command = windows_codex_launch_command(Path::new("Codex.exe"), &home);
        assert!(command
            .get_envs()
            .any(|(name, value)| name == "CODEX_HOME" && value == Some(home.as_os_str())));
        assert!(codex_store_home_supported(&home, &home, None));
        assert!(codex_store_home_supported(
            &home,
            &home,
            Some(home.as_os_str())
        ));
        assert!(!codex_store_home_supported(
            &home.join("custom"),
            &home,
            None
        ));
        assert!(!codex_store_home_supported(
            &home,
            &home,
            Some(std::ffi::OsStr::new("relative-home"))
        ));
        assert!(!codex_store_home_supported(
            &home,
            &home,
            Some(home.join("other").as_os_str())
        ));
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "cc-switch-platform-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn file(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"fixture").unwrap();
            path
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn windows_cli_finds_native_and_npm_installs_without_unix_names() {
        let home = Path::new("test-home");
        let appdata = Path::new("test-appdata");
        let path_dirs = vec![PathBuf::from("path-bin")];
        let candidates = windows_cli_candidates(home, Some(appdata), &path_dirs);
        assert!(candidates.contains(&home.join(".local/bin/claude.exe")));
        assert!(candidates.contains(&appdata.join("npm/claude.cmd")));
        assert!(candidates.contains(&path_dirs[0].join("claude.exe")));
        assert!(candidates.contains(&path_dirs[0].join("claude.cmd")));
        assert!(!candidates.contains(&path_dirs[0].join("claude")));
    }

    #[test]
    fn windows_cli_does_not_require_appdata() {
        assert!(!windows_cli_candidates(Path::new("home"), None, &[]).is_empty());
    }

    #[test]
    fn windows_desktop_finds_direct_and_versioned_claude_installations() {
        let fixture = Fixture::new();
        let executable = fixture.file("Programs/Claude/Claude.exe");
        assert_eq!(
            windows_desktop_executable("claude-desktop", &fixture.0),
            Some(executable)
        );
        fs::remove_dir_all(fixture.0.join("Programs")).unwrap();
        let executable = fixture.file("Claude/app-1.2.3/Claude.exe");
        assert_eq!(
            windows_desktop_executable("claude-desktop", &fixture.0),
            Some(executable)
        );
    }

    #[test]
    fn windows_desktop_detects_only_actual_codex_desktop_files() {
        let fixture = Fixture::new();
        fixture.file("Microsoft/WindowsApps/codex.exe");
        fixture.file("Programs/Codex/Codex.exe/not-an-executable");
        assert_eq!(windows_desktop_executable("codex", &fixture.0), None);
        fs::remove_dir_all(fixture.0.join("Programs/Codex/Codex.exe")).unwrap();
        let executable = fixture.file("Programs/Codex/Codex.exe");
        assert_eq!(
            windows_desktop_executable("codex", &fixture.0),
            Some(executable)
        );
        fs::remove_dir_all(fixture.0.join("Programs/Codex")).unwrap();
        let executable = fixture.file("Programs/ChatGPT/ChatGPT.exe");
        assert_eq!(
            windows_desktop_executable("codex", &fixture.0),
            Some(executable)
        );
        assert_eq!(windows_desktop_executable("unknown", &fixture.0), None);
    }

    #[test]
    fn versioned_install_selection_is_deterministic_and_ignores_other_dirs() {
        let fixture = Fixture::new();
        fixture.file("Claude/cache/Claude.exe");
        fixture.file("Claude/app-2.3.0/Claude.exe");
        let latest = fixture.file("Claude/app-2.10.0/Claude.exe");
        assert_eq!(
            windows_desktop_executable("claude-desktop", &fixture.0),
            Some(latest)
        );
    }

    #[test]
    fn windows_store_codex_entry_resolves_chatgpt_aumid() {
        let output = "ChatGPT\tOpenAI.Codex_2p2nqsd0c76g0!App\r\nOther\tVendor.Other_app!App\r\n";
        assert_eq!(
            find_windows_store_app_id("codex", output),
            Some("OpenAI.Codex_2p2nqsd0c76g0!App".into())
        );
    }

    #[test]
    fn windows_store_parser_rejects_malformed_rows() {
        let output = "ChatGPT\tOpenAI.Codex_2p2nqsd0c76g0!App\r\nmalformed\r\n";
        assert_eq!(parse_windows_start_apps(output).len(), 1);
    }

    #[test]
    fn windows_store_rejects_display_name_and_package_name_lookalikes() {
        let output = concat!(
            "ChatGPT\tUnrelated.Package_publisher!App\r\n",
            "Codex\tOpenAI.Codex_unverifiedpublisher!App\r\n",
            "Claude\tUnrelated.Package_publisher!App\r\n",
            "Other\tUnrelated.Claude_publisher!App\r\n",
        );
        assert_eq!(find_windows_store_app_id("codex", output), None);
        assert_eq!(find_windows_store_app_id("claude-desktop", output), None);
    }

    #[test]
    fn windows_store_selects_verified_identity_after_untrusted_names() {
        let output = concat!(
            "ChatGPT\tUnrelated.Package_publisher!App\r\n",
            "Localized client\tOpenAI.Codex_2p2nqsd0c76g0!App\r\n",
        );
        assert_eq!(
            find_windows_store_app_id("codex", output),
            Some("OpenAI.Codex_2p2nqsd0c76g0!App".into())
        );
        assert_eq!(find_windows_store_app_id("claude-desktop", output), None);
        assert_eq!(find_windows_store_app_id("unknown", output), None);
    }

    #[test]
    fn windows_running_check_matches_exact_csv_image_name() {
        assert!(tasklist_contains(
            "\"Claude.exe\",\"42\",\"Console\",\"1\",\"1 K\"\r\n",
            "claude.exe"
        ));
        assert!(!tasklist_contains(
            "\"OtherClaude.exe\",\"42\"",
            "Claude.exe"
        ));
        assert!(!tasklist_contains(
            "INFO: No tasks are running which match the specified criteria.",
            "Claude.exe"
        ));
    }

    #[test]
    fn windows_batch_discovery_never_turns_install_paths_into_shell_source() {
        for install in [
            "tools&other/claude.cmd",
            "tools with spaces/CLAUDE.CMD",
            "tools (local)/claude.bat",
        ] {
            let executable = Path::new(install);
            let command = windows_launch_command(executable, Some(Path::new("project & more")));
            assert_eq!(command.get_program(), executable.as_os_str());
            assert_eq!(command.get_args().count(), 0);
        }
    }

    #[test]
    #[cfg(windows)]
    fn windows_batch_launch_executes_fixture_with_spaces_and_metacharacters() {
        let fixture = Fixture::new();
        for install in ["npm&local", "npm local"] {
            let executable = fixture.file(&format!("{install}/claude.cmd"));
            // This is an isolated fixture, never the user's installed client.
            fs::write(&executable, b"@echo off\r\necho fixture-ok\r\n").unwrap();
            let output = windows_launch_command(&executable, Some(&fixture.0))
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "fixture-ok");
        }
    }

    #[test]
    fn windows_launch_preserves_executable_and_working_directory_parameters() {
        let exe = Path::new("tools with spaces/claude.cmd");
        let directory = Path::new("project & ' quotes");
        let command = windows_launch_command(exe, Some(directory));
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(command.get_args().count(), 0);
        assert_eq!(command.get_current_dir(), Some(directory));
        assert_eq!(
            windows_launch_command(Path::new("claude.exe"), None).get_program(),
            "claude.exe"
        );
        assert_eq!(windows_launch_command(exe, None).get_current_dir(), None);
    }
}
