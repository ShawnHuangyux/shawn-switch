//! Workspace launch/restart policy. CLI sessions never own other sessions;
//! desktop restart only requests a graceful close for a verified target.
#[cfg(any(windows, test))]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub(crate) trait ClientControl {
    fn running(&mut self) -> Result<bool, String>;
    fn request_quit(&mut self) -> Result<bool, String>;
    fn wait_for_exit(&mut self) -> Result<bool, String>;
}

/// An inconclusive read leaves the restart pending. Launch will recheck the
/// same target before attempting either an open or a graceful quit.
pub(crate) fn restart_pending(control: &mut impl ClientControl) -> bool {
    control.running().unwrap_or(true)
}

pub(crate) struct LaunchOutcome {
    pub launched: bool,
    pub message: String,
}

pub(crate) fn execute_launch(
    control: &mut impl ClientControl,
    cli: bool,
    restart: bool,
    verified_identity: bool,
    open: impl FnOnce() -> Result<(), String>,
) -> Result<LaunchOutcome, String> {
    if cli {
        open()?;
        return Ok(LaunchOutcome {
            launched: true,
            message: "已提交新项目会话以加载配置；原有 CLI 会话保留，请在终端确认新会话回答".into(),
        });
    }
    if control.running()? {
        if !restart || !verified_identity {
            return Ok(manual_exit());
        }
        if !control.request_quit()? || !control.wait_for_exit()? {
            return Ok(manual_exit());
        }
    }
    open()?;
    Ok(LaunchOutcome {
        launched: true,
        message: "客户端启动请求已提交；请在客户端确认新配置加载和真实回答".into(),
    })
}

fn manual_exit() -> LaunchOutcome {
    LaunchOutcome {
        launched: false,
        message: "请先在客户端保存任务并完全退出，然后再次点击打开；不会强制结束进程".into(),
    }
}

/// Only our helper process is terminated on timeout, never a client process.
pub(crate) fn run_bounded(command: &mut Command, timeout: Duration) -> Result<Output, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "无法执行客户端查询/启动辅助程序".to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        if child
            .try_wait()
            .map_err(|_| "无法查询辅助程序状态".to_string())?
            .is_some()
        {
            let output = child
                .wait_with_output()
                .map_err(|_| "无法读取辅助程序结果".to_string())?;
            return if output.status.success() {
                Ok(output)
            } else {
                Err("客户端操作未完成；请保存任务并手动退出后重试".into())
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("客户端操作超时；未强制结束客户端，请保存任务并手动退出后重试".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(any(windows, test))]
const WINDOWS_QUERY: &str = r#"
$ErrorActionPreference = 'Stop'
$target = $env:CC_SWITCH_TARGET_EXE
if (!$target) {
    $packages = @(Get-AppxPackage -Name OpenAI.Codex | Where-Object { $_.PackageFamilyName -ceq 'OpenAI.Codex_2p2nqsd0c76g0' })
    if ($packages.Count -ne 1) { throw 'Cannot verify Codex Store package' }
    $manifest = Get-AppxPackageManifest -Package $packages[0].PackageFullName
    $apps = @($manifest.Package.Applications.Application | Where-Object { $_.Id -ceq 'App' })
    if ($apps.Count -ne 1 -or !$apps[0].Executable) { throw 'Cannot verify Codex Store executable' }
    $target = Join-Path $packages[0].InstallLocation $apps[0].Executable
}
$target = [IO.Path]::GetFullPath($target)
$name = [IO.Path]::GetFileNameWithoutExtension($target)
foreach ($p in @(Get-Process -ErrorAction Stop)) {
    if ($p.ProcessName -ne $name) { continue }
    if (!$p.Path) { throw 'Cannot verify process identity' }
    if ([String]::Equals([IO.Path]::GetFullPath($p.Path), $target, [StringComparison]::OrdinalIgnoreCase)) {
        'running'
        exit 0
    }
}
'stopped'
"#;
#[cfg(any(windows, test))]
const WINDOWS_QUIT: &str = r#"$ErrorActionPreference='Stop'; $target=[IO.Path]::GetFullPath($env:CC_SWITCH_TARGET_EXE); $names=$env:CC_SWITCH_CLIENT_NAMES -split ','; foreach($p in @(Get-Process -ErrorAction Stop)){ if($names -contains $p.ProcessName){ $path=$p.Path; if(!$path){throw 'Cannot verify process identity'}; if([String]::Equals([IO.Path]::GetFullPath($path),$target,[StringComparison]::OrdinalIgnoreCase)){ $verified=Get-Process -Id $p.Id -ErrorAction Stop; if(![String]::Equals([IO.Path]::GetFullPath($verified.Path),$target,[StringComparison]::OrdinalIgnoreCase)){throw 'Process identity changed'}; if(!$verified.CloseMainWindow()){'refused';exit 0} } } }; 'accepted'"#;

#[cfg(any(windows, test))]
pub(crate) fn windows_control_command(target: Option<&Path>, names: &str, quit: bool) -> Command {
    let mut command = Command::new("powershell.exe");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        if quit { WINDOWS_QUIT } else { WINDOWS_QUERY },
    ]);
    command.env(
        "CC_SWITCH_TARGET_EXE",
        target.map(|p| p.as_os_str()).unwrap_or_default(),
    );
    command.env("CC_SWITCH_CLIENT_NAMES", names);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

pub(crate) struct DesktopControl {
    pub app: String,
    pub target: Option<PathBuf>,
}
impl DesktopControl {
    pub(crate) fn verified_identity(&self) -> bool {
        self.app != "claude" && self.target.as_ref().is_some_and(|p| p.is_absolute())
    }
    fn query(&self, timeout: Duration) -> Result<bool, String> {
        #[cfg(windows)]
        let mut command = windows_control_command(
            self.target.as_deref(),
            if self.app == "codex" {
                "Codex,ChatGPT"
            } else {
                "Claude"
            },
            false,
        );
        #[cfg(not(windows))]
        let mut command = {
            let path = self
                .target
                .as_deref()
                .ok_or_else(|| "无法确定客户端安装身份".to_string())?;
            let mut command = Command::new("/usr/bin/osascript");
            command
                .args([
                    "-e",
                    "on run argv\nreturn running of application (item 1 of argv)\nend run",
                ])
                .arg(path);
            command
        };
        let output = run_bounded(&mut command, timeout)?;
        match String::from_utf8_lossy(&output.stdout).trim() {
            "true" | "running" => Ok(true),
            "false" | "stopped" => Ok(false),
            _ => Err("无法确认客户端是否已经退出；请保存任务并手动退出后重试".into()),
        }
    }
}
impl ClientControl for DesktopControl {
    fn running(&mut self) -> Result<bool, String> {
        self.query(Duration::from_secs(4))
    }
    fn request_quit(&mut self) -> Result<bool, String> {
        if !self.verified_identity() {
            return Ok(false);
        }
        #[cfg(windows)]
        let mut command = windows_control_command(
            self.target.as_deref(),
            if self.app == "codex" {
                "Codex,ChatGPT"
            } else {
                "Claude"
            },
            true,
        );
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("/usr/bin/osascript");
            command.args(["-e", "on run argv\ntell application (item 1 of argv) to quit\nreturn \"accepted\"\nend run"]).arg(self.target.as_ref().unwrap());
            command
        };
        let output = run_bounded(&mut command, Duration::from_secs(8))?;
        match String::from_utf8_lossy(&output.stdout).trim() {
            "accepted" => Ok(true),
            "refused" => Ok(false),
            _ => Err("客户端未确认退出；请手动保存并退出后重试".into()),
        }
    }
    fn wait_for_exit(&mut self) -> Result<bool, String> {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            if !self.query(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_secs(2)),
            )? {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct FakeControl {
        running: Result<bool, String>,
        quit: Result<bool, String>,
        exited: Result<bool, String>,
        calls: Vec<&'static str>,
    }
    impl Default for FakeControl {
        fn default() -> Self {
            Self {
                running: Ok(true),
                quit: Ok(true),
                exited: Ok(true),
                calls: vec![],
            }
        }
    }
    impl ClientControl for FakeControl {
        fn running(&mut self) -> Result<bool, String> {
            self.calls.push("query");
            self.running.clone()
        }
        fn request_quit(&mut self) -> Result<bool, String> {
            self.calls.push("quit");
            self.quit.clone()
        }
        fn wait_for_exit(&mut self) -> Result<bool, String> {
            self.calls.push("wait");
            self.exited.clone()
        }
    }
    #[test]
    fn applied_binding_checks_only_the_target_and_keeps_unknown_pending() {
        for (running, expected) in [
            (Ok(false), false),
            (Ok(true), true),
            (Err("unknown".into()), true),
        ] {
            let mut fake = FakeControl {
                running,
                ..Default::default()
            };
            assert_eq!(restart_pending(&mut fake), expected);
            assert_eq!(fake.calls, ["query"]);
        }
    }
    #[test]
    fn cli_new_session_never_queries_or_terminates_existing_sessions() {
        let mut fake = FakeControl::default();
        let mut opened = 0;
        let result = execute_launch(&mut fake, true, true, true, || {
            opened += 1;
            Ok(())
        })
        .unwrap();
        assert!(result.launched);
        assert_eq!(opened, 1);
        assert!(fake.calls.is_empty());
    }
    #[test]
    fn unverified_running_store_requires_manual_exit_and_can_open_after_exit() {
        let mut fake = FakeControl::default();
        let mut opened = 0;
        let result = execute_launch(&mut fake, false, true, false, || {
            opened += 1;
            Ok(())
        })
        .unwrap();
        assert!(!result.launched);
        assert_eq!(opened, 0);
        assert_eq!(fake.calls, vec!["query"]);
        fake.running = Ok(false);
        fake.calls.clear();
        let result = execute_launch(&mut fake, false, true, false, || {
            opened += 1;
            Ok(())
        })
        .unwrap();
        assert!(result.launched);
        assert_eq!(opened, 1);
        assert_eq!(fake.calls, vec!["query"]);
    }
    #[test]
    fn query_errors_never_turn_into_launch_permission() {
        let mut fake = FakeControl {
            running: Err("query failed".into()),
            ..Default::default()
        };
        assert!(
            execute_launch(&mut fake, false, true, true, || panic!("must not launch")).is_err()
        );
        assert_eq!(fake.calls, vec!["query"]);
    }
    #[test]
    fn quit_errors_refusal_and_exit_timeout_never_launch() {
        for (quit, exited) in [
            (Err("quit failed".into()), Ok(true)),
            (Ok(false), Ok(true)),
            (Ok(true), Ok(false)),
            (Ok(true), Err("wait failed".into())),
        ] {
            let mut fake = FakeControl {
                quit,
                exited,
                ..Default::default()
            };
            let result = execute_launch(&mut fake, false, true, true, || panic!("must not launch"));
            assert!(result.is_err() || !result.unwrap().launched);
        }
    }
    #[test]
    fn non_restart_request_never_closes_a_running_desktop() {
        let mut fake = FakeControl::default();
        assert!(
            !execute_launch(&mut fake, false, false, true, || panic!("must not launch"))
                .unwrap()
                .launched
        );
        assert_eq!(fake.calls, vec!["query"]);
    }
    #[test]
    fn verified_graceful_restart_launches_exactly_once_after_exit() {
        let mut fake = FakeControl::default();
        let mut opened = 0;
        let result = execute_launch(&mut fake, false, true, true, || {
            opened += 1;
            Ok(())
        })
        .unwrap();
        assert!(result.launched);
        assert_eq!(opened, 1);
        assert_eq!(fake.calls, vec!["query", "quit", "wait"]);
    }
    #[test]
    fn windows_identity_path_is_data_and_quit_is_graceful() {
        let path = Path::new("C:\\Apps & ' quoted\\Claude.exe");
        let command = windows_control_command(Some(path), "Claude", true);
        let args: Vec<_> = command.get_args().map(|v| v.to_string_lossy()).collect();
        assert!(args.last().unwrap().contains("CloseMainWindow"));
        assert!(args.last().unwrap().contains("Process identity changed"));
        assert!(!args.iter().any(|v| v.contains(path.to_str().unwrap())));
        assert!(!args.last().unwrap().contains("taskkill"));
        assert!(!args.last().unwrap().contains(".Kill("));
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "CC_SWITCH_TARGET_EXE" && value == Some(path.as_os_str())));
    }
    #[test]
    #[cfg(unix)]
    fn bounded_helpers_propagate_nonzero_and_timeout_without_client_processes() {
        let mut failure = Command::new("/bin/sh");
        failure.args(["-c", "exit 7"]);
        assert!(run_bounded(&mut failure, Duration::from_secs(1)).is_err());
        let started = Instant::now();
        let mut timeout = Command::new("/bin/sleep");
        timeout.arg("2");
        assert!(run_bounded(&mut timeout, Duration::from_millis(20)).is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
