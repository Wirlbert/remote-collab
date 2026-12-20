use super::{keyboard::class_name, *};
use std::{collections::HashMap, time::Instant};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::*,
    System::Threading::*,
};

const UWP_ROOT: &str = "ApplicationFrameWindow";
const UWP_TARGETS: [&str; 2] = [
    "Windows.UI.Core.CoreWindow",
    "Microsoft.UI.Content.DesktopChildSiteBridge",
];

fn integrity(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    // SAFETY: process is live; the output handle is closed exactly once after querying it.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut bytes = 0;
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut bytes);
        // Allocate in pointer-sized units to align TOKEN_MANDATORY_LABEL and its trailing SID.
        let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let result = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        );
        let _ = CloseHandle(token);
        result.ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let sid = label.Label.Sid;
        let index = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, index.into()))
    }
}
fn higher(host: u32, target: u32) -> Posted {
    if target > host {
        Err(Reason::Elevated)
    } else {
        Ok(())
    }
}
fn compare(pid: u32) -> Posted {
    // SAFETY: Both process handles remain valid during integrity queries. Only the owned one is closed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .map_err(|_| Reason::Elevated)?;
        let level = integrity(process);
        let _ = CloseHandle(process);
        higher(
            integrity(GetCurrentProcess()).ok_or(Reason::Elevated)?,
            level.ok_or(Reason::Elevated)?,
        )
    }
}

#[derive(Default)]
pub(super) struct Targets(HashMap<Win, (u32, Instant, Posted)>);
impl Targets {
    pub(super) fn check(&mut self, root: Win, w: Win, policy: &Policy) -> Posted {
        let mut pid = 0;
        // SAFETY: pid is writable and no window data is retained by reference.
        if unsafe { GetWindowThreadProcessId(hwnd(root), Some(&mut pid)) } == 0 {
            return Err(Reason::NoTarget);
        }
        if pid == std::process::id() {
            return if policy.block_own_process {
                Err(Reason::OwnWindow)
            } else {
                Ok(())
            };
        }
        // A single root can contain both classic and modern child windows.
        if UWP_TARGETS.contains(&class_name(w).as_str()) {
            return Err(Reason::Uwp);
        }
        let now = Instant::now();
        self.0
            .retain(|_, (_, at, _)| now.duration_since(*at) < Duration::from_secs(2));
        if let Some((id, _, result)) = self.0.get(&root)
            && *id == pid
        {
            return *result;
        }
        let result = if class_name(root) == UWP_ROOT {
            Err(Reason::Uwp)
        } else {
            compare(pid)
        };
        self.0.insert(root, (pid, now, result));
        result
    }
}
#[test]
fn integrity_comparison() {
    assert_eq!(higher(2, 3), Err(Reason::Elevated));
    assert_eq!(higher(2, 2), Ok(()));
    assert_eq!(higher(2, 1), Ok(()));
    assert_eq!(compare(std::process::id()), Ok(()));
}
