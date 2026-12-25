//! OS boundaries shared by all native engines. A saved PID alone is not ownership.
use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::process::Command;

#[cfg(windows)]
mod windows;

pub(crate) fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(not(windows))]
    Command::new(program)
}

pub fn valid_executable(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

#[cfg(test)]
pub fn test_executable(path: impl AsRef<Path>) {
    std::fs::write(path.as_ref(), []).unwrap();
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path.as_ref(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NativeProcess {
    pid: u32,
    program: String,
    #[cfg(any(target_os = "linux", windows))]
    #[serde(default)]
    identity: Option<String>,
}

impl NativeProcess {
    pub fn capture(pid: u32, program: String) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        let identity =
            Some(linux::identity(pid).ok_or("Cannot verify the new server process group")?);
        #[cfg(windows)]
        let identity = Some(windows::identity(pid)
            .ok_or("Cannot verify the new Windows server process")?.1);
        Ok(Self {
            pid,
            program,
            #[cfg(any(target_os = "linux", windows))]
            identity,
        })
    }
}

pub fn configure_native(command: &mut Command) {
    #[cfg(target_os = "linux")]
    command.process_group(0);
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

#[cfg(target_os = "linux")]
mod linux {
    use super::NativeProcess;
    use rustix::process::{Pid, Signal, kill_process_group};
    use std::{fs, time::Duration};

    // /proc/<pid>/stat puts the executable name in parentheses. It can contain
    // spaces and ')' characters. Fields 5 and 22 are pgrp and starttime.
    fn member_start(pid: u32, group: u32) -> Option<u64> {
        let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
        let text = String::from_utf8_lossy(&stat);
        let mut fields = text.rsplit_once(") ")?.1.split_ascii_whitespace();
        if matches!(fields.next()?, "Z" | "X") || fields.nth(1)?.parse::<u32>().ok()? != group {
            return None;
        }
        fields.nth(16)?.parse().ok()
    }

    pub(super) fn identity(pid: u32) -> Option<String> {
        if pid <= 1 || pid > i32::MAX as u32 {
            return None;
        }
        let started = member_start(pid, pid)?;
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(format!("{}:{started}", boot.trim()))
    }

    // A launcher may exit before its GPU workers. Remember which live processes
    // belong to the verified group so we never escalate on a group number alone.
    async fn members(group: u32) -> Result<Vec<(u32, u64)>, String> {
        tokio::task::spawn_blocking(move || {
            let mut live = Vec::new();
            for entry in fs::read_dir("/proc").map_err(|e| e.to_string())? {
                let name = entry.map_err(|e| e.to_string())?.file_name();
                if let Ok(pid) = name.to_string_lossy().parse()
                    && let Some(start) = member_start(pid, group)
                {
                    live.push((pid, start));
                }
            }
            Ok(live)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    impl NativeProcess {
        pub async fn matches(&self) -> bool {
            self.identity.is_some() && identity(self.pid) == self.identity
        }

        pub async fn stop(&self) -> Result<(), String> {
            let known = members(self.pid).await?;
            if !self.matches().await {
                return Err(
                    "Server identity changed. Refusing to stop an unrelated process.".into(),
                );
            }
            let group = Pid::from_raw(self.pid as i32).ok_or("Invalid process group")?;
            // The leader may already have been reaped during the grace period.
            let alive = || {
                known
                    .iter()
                    .any(|&(pid, start)| member_start(pid, self.pid) == Some(start))
            };
            for (signal, polls) in [(Signal::TERM, 30), (Signal::KILL, 10)] {
                if !alive() {
                    break;
                }
                match kill_process_group(group, signal) {
                    Ok(()) => {}
                    Err(rustix::io::Errno::SRCH) => break,
                    Err(e) => return Err(e.to_string()),
                }
                for _ in 0..polls {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if !alive() {
                        break;
                    }
                }
            }
            if members(self.pid).await?.is_empty() {
                Ok(())
            } else {
                Err("Server workers remain in the group. Check them before restarting.".into())
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
impl NativeProcess {
    pub async fn matches(&self) -> bool {
        let expected = Path::new(&self.program)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if expected.is_empty() {
            return false;
        }
        let filter = format!("PID eq {}", self.pid);
        let Ok(output) = hidden_command("tasklist")
            .args(["/fi", &filter, "/fo", "csv", "/nh"])
            .output()
            .await
        else {
            return false;
        };
        let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
        output.status.success()
            && stdout.contains(&format!("\"{expected}\""))
            && stdout.contains(&format!("\"{}\"", self.pid))
    }

    pub async fn stop(&self) -> Result<(), String> {
        let output = hidden_command("taskkill")
            .args(["/pid", &self.pid.to_string(), "/t", "/f"])
            .output()
            .await
            .map_err(|e| format!("Could not stop process {}: {e}", self.pid))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{fs, process::Stdio, time::Duration};
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[test]
    fn executable_permission_matters_not_the_filename() {
        let dir = std::env::temp_dir().join(format!("host-bin-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let missing_bit = dir.join("wrong.exe");
        fs::write(&missing_bit, []).unwrap();
        let server = dir.join("my server");
        test_executable(&server);
        assert!(valid_executable(&server));
        assert!(!valid_executable(&missing_bit));
        assert!(!valid_executable(&dir));
        assert!(!valid_executable(Path::new("my server")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reconnect_verifies_identity_and_stop_reaches_workers() {
        stop_group("sleep 30 & echo $!; wait");
    }

    #[test]
    fn stop_reaches_worker_that_ignores_term_after_launcher_exits() {
        // The worker announces its PID only after installing SIG_IGN.
        stop_group(r#"sh -c 'trap "" TERM; echo $$; exec sleep 30' & wait"#);
    }

    fn stop_group(script: &str) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut command = Command::new("/bin/sh");
            configure_native(&mut command);
            let mut child = command
                .args(["-c", script])
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let mut out = BufReader::new(child.stdout.take().unwrap()).lines();
            let worker: u32 = out.next_line().await.unwrap().unwrap().parse().unwrap();
            let pid = child.id().unwrap();
            assert!(
                linux::identity(worker).is_none(),
                "worker is not the group leader"
            );
            let owner = NativeProcess::capture(pid, "/bin/sh".into()).unwrap();
            let restored: NativeProcess =
                serde_json::from_value(serde_json::to_value(&owner).unwrap()).unwrap();
            assert!(restored.matches().await);
            let mut stale = restored.clone();
            stale.identity = Some("different-boot:42".into());
            assert!(stale.stop().await.is_err());
            stale.identity = None;
            assert!(!stale.matches().await);
            assert!(child.try_wait().unwrap().is_none());
            restored.stop().await.unwrap();
            tokio::time::timeout(Duration::from_secs(3), child.wait())
                .await
                .unwrap()
                .unwrap();
            assert!(!restored.matches().await);
            if let Ok(stat) = fs::read_to_string(format!("/proc/{worker}/stat")) {
                assert!(
                    stat.contains(") Z ") || stat.contains(") X "),
                    "worker survived"
                );
            }
        });
    }
}
