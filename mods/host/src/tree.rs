#[cfg(windows)]
pub use windows::{Tree, start};

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::{ChildExt, CommandExt};
    use std::process::{Child, Command};
    use std::ptr;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED, ResumeThread};

    pub struct Tree(HANDLE);

    unsafe impl Send for Tree {}
    unsafe impl Sync for Tree {}

    impl Drop for Tree {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    impl Tree {
        fn new() -> io::Result<Self> {
            let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let tree = Self(job);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let set = unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                )
            };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(tree)
        }

        pub fn end(&self) {
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    pub fn start(command: &mut Command) -> io::Result<(Child, Tree)> {
        let tree = Tree::new()?;
        let mut child = command
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;
        let is_started = unsafe {
            AssignProcessToJobObject(tree.0, child.as_raw_handle()) != 0
                && ResumeThread(child.main_thread_handle().as_raw_handle()) != u32::MAX
        };
        if !is_started {
            let error = io::Error::last_os_error();
            child.kill()?;
            child.wait()?;
            return Err(error);
        }
        Ok((child, tree))
    }
}

#[cfg(target_os = "linux")]
pub use linux::{Tree, start};

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    pub struct Tree(u32);

    impl Tree {
        pub fn end(&self) {
            unsafe { libc::kill(-(self.0 as i32), libc::SIGKILL) };
        }
    }

    pub fn start(command: &mut Command) -> io::Result<(Child, Tree)> {
        command.process_group(0);
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
        let child = command.spawn()?;
        let tree = Tree(child.id());
        Ok((child, tree))
    }
}
