use super::{NativeProcess, hidden_command};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{FILETIME, WAIT_TIMEOUT},
    System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        QueryFullProcessImageNameW, WaitForSingleObject,
    },
};

// Query both values on one handle. A PID and executable name can recur after a restart.
pub(super) fn identity(pid: u32) -> Option<(OwnedHandle, String)> {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: OpenProcess returns a fresh handle or null. OwnedHandle closes it
    // on every path. The buffers outlive the calls and len counts UTF-16 units.
    let handle = unsafe {
        let raw = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if raw.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        if GetProcessTimes(raw, &mut creation, &mut exit, &mut kernel, &mut user) == 0
            || QueryFullProcessImageNameW(raw, 0, path.as_mut_ptr(), &mut len) == 0
            || WaitForSingleObject(raw, 0) != WAIT_TIMEOUT
        {
            return None;
        }
        handle
    };
    let image = String::from_utf16(&path[..len as usize]).ok()?;
    Some((
        handle,
        format!(
            "{}:{}:{image}",
            creation.dwHighDateTime, creation.dwLowDateTime
        ),
    ))
}

impl NativeProcess {
    fn verified(&self) -> Option<OwnedHandle> {
        let expected = self.identity.as_ref()?;
        let (handle, actual) = identity(self.pid)?;
        (expected == &actual).then_some(handle)
    }

    pub async fn matches(&self) -> bool {
        self.verified().is_some()
    }

    pub async fn stop(&self) -> Result<(), String> {
        // Retain the verified process object through tree termination.
        let _handle = self
            .verified()
            .ok_or("Cannot verify server identity. Refusing to stop this process.")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_saved_process_instance_can_be_stopped() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let mut child = hidden_command("cmd.exe")
                    .args(["/d", "/q"])
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .unwrap();
                let owner = NativeProcess::capture(child.id().unwrap(), "cmd.exe".into()).unwrap();
                let mut restored: NativeProcess =
                    serde_json::from_str(&serde_json::to_string(&owner).unwrap()).unwrap();
                assert!(restored.matches().await);
                for stale in [None, Some("different creation time".into())] {
                    restored.identity = stale;
                    assert!(!restored.matches().await);
                    assert!(restored.stop().await.is_err());
                    assert!(child.try_wait().unwrap().is_none());
                }
                owner.stop().await.unwrap();
                child.wait().await.unwrap();
                assert!(!owner.matches().await);
            });
    }
}
