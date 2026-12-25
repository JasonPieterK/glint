//! Kill-on-close job: the model servers die with Glint, also after a crash or a forced kill.
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::sync::OnceLock;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;

/// Only for our own servers. Apps the user asked to open must not join the job.
pub fn kill_with_parent(child: BorrowedHandle<'_>) {
    // The job handle is never closed. Windows closes it when this process ends.
    static JOB: OnceLock<Option<isize>> = OnceLock::new();
    let job = *JOB.get_or_init(|| {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is the struct this class expects and its size is passed with it.
        unsafe {
            let job = CreateJobObjectW(None, None).ok()?;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            )
            .ok()?;
            Some(job.0 as isize)
        }
    });
    if let Some(job) = job {
        // SAFETY: both handles are open for the length of the call.
        let _ = unsafe {
            AssignProcessToJobObject(HANDLE(job as *mut _), HANDLE(child.as_raw_handle()))
        };
    }
}

/// A job around one child and everything it starts. Dropping it lets them all live on.
pub struct Tree(HANDLE);

impl Tree {
    pub fn new(child: BorrowedHandle<'_>) -> Option<Self> {
        // SAFETY: plain creation without a name; Drop closes the handle.
        let tree = Self(unsafe { CreateJobObjectW(None, None) }.ok()?);
        // SAFETY: both handles are open for the length of the call.
        unsafe { AssignProcessToJobObject(tree.0, HANDLE(child.as_raw_handle())) }.ok()?;
        Some(tree)
    }

    pub fn kill(&self) {
        // SAFETY: the job handle is open until Drop.
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsHandle;
    use windows::Win32::System::JobObjects::IsProcessInJob;

    #[test]
    fn child_joins_the_job() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        kill_with_parent(child.as_handle());
        let mut inside = Default::default();
        // SAFETY: the child handle is open and `inside` is a local out value.
        unsafe { IsProcessInJob(HANDLE(child.as_raw_handle()), None, &mut inside) }.unwrap();
        let _ = child.kill();
        assert!(inside.as_bool());
    }
}
