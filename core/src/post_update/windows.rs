use super::{CommandResult, CommandSettings};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::{self, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

// Bind approval to both this user and this machine, including for roaming Windows profiles.
pub(super) fn protect(data: &[u8]) -> Option<String> {
    let user = dpapi(data, Some(0))?;
    Some(STANDARD.encode(dpapi(&user, Some(CRYPTPROTECT_LOCAL_MACHINE))?))
}

pub(super) fn matches_proof(proof: &str, data: &[u8]) -> bool {
    STANDARD
        .decode(proof)
        .ok()
        .and_then(|bytes| dpapi(&bytes, None))
        .and_then(|user| dpapi(&user, None))
        .is_some_and(|plain| plain == data)
}

fn dpapi(data: &[u8], protect: Option<u32>) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Windows borrows the input only for the call and returns a LocalAlloc buffer.
    unsafe {
        match protect {
            Some(flags) => {
                CryptProtectData(&input, None, None, None, None, flags | CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            }
            None => CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output),
        }
        .ok()?;
        if output.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(bytes)
    }
}

fn handle(value: &impl AsRawHandle) -> HANDLE {
    HANDLE(value.as_raw_handle())
}

/// Start suspended so even a short-lived launcher cannot leave descendants outside our job.
fn start(child: &Child, job: &OwnedHandle) -> windows::core::Result<()> {
    // All handles returned here are owned by this function. Only resume the new child's initial thread.
    unsafe {
        AssignProcessToJobObject(handle(job), handle(child))?;
        let snapshot = OwnedHandle::from_raw_handle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?.0);
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        Thread32First(handle(&snapshot), &mut entry)?;
        while entry.th32OwnerProcessID != child.id() {
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            Thread32Next(handle(&snapshot), &mut entry)?;
        }
        let thread = OwnedHandle::from_raw_handle(OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)?.0);
        if ResumeThread(handle(&thread)) == u32::MAX {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

fn job() -> windows::core::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // The last handle closes on timeout, on error or if Karakuri itself exits.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        SetInformationJobObject(
            handle(&job),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        Ok(job)
    }
}

fn finished(job: &OwnedHandle) -> windows::core::Result<bool> {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    unsafe {
        QueryInformationJobObject(
            Some(handle(job)),
            JobObjectBasicAccountingInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            None,
        )?;
    }
    Ok(info.ActiveProcesses == 0)
}

#[derive(Default)]
struct Tail {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Tail {
    /// Read only available bytes. A silent stream must never block the other pipe or the deadline.
    fn drain(&mut self, stream: &mut (impl Read + AsRawHandle)) -> io::Result<bool> {
        let mut available = 0;
        unsafe {
            if PeekNamedPipe(handle(stream), None, 0, None, Some(&mut available), None).is_err() || available == 0 {
                return Ok(false);
            }
        }
        const LIMIT: usize = 4096;
        let mut buffer = [0; LIMIT];
        let count = stream.read(&mut buffer[..LIMIT.min(available as usize)])?;
        let discard = (self.bytes.len() + count).saturating_sub(LIMIT);
        self.truncated |= discard > 0;
        self.bytes.drain(..discard);
        self.bytes.extend_from_slice(&buffer[..count]);
        Ok(count != 0)
    }
}

pub(super) fn run(settings: &CommandSettings, directory: &str) -> CommandResult {
    let mut stdout = Tail::default();
    let mut stderr = Tail::default();
    let mut result = CommandResult::default();
    let mut execute = || -> Result<(), String> {
        let job = job().map_err(|error| error.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(settings.timeout_seconds.into());
        let mut child = Command::new(&settings.executable)
            .args(&settings.arguments)
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags((CREATE_NO_WINDOW | CREATE_SUSPENDED).0)
            .spawn()
            .map_err(|error| format!("Couldn't start the command: {error}"))?;
        if let Err(error) = start(&child, &job) {
            // The new command has never run. No existing app belongs to the job.
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Couldn't start the command safely: {error}"));
        }
        let mut out = child.stdout.take().unwrap();
        let mut err = child.stderr.take().unwrap();
        loop {
            let read = stdout.drain(&mut out).map_err(|error| error.to_string())?
                | stderr.drain(&mut err).map_err(|error| error.to_string())?;
            if !read && finished(&job).map_err(|error| error.to_string())? {
                // Capture remaining bytes written between the last reads and process exit.
                while stdout.drain(&mut out).map_err(|error| error.to_string())? {}
                while stderr.drain(&mut err).map_err(|error| error.to_string())? {}
                let status = child.wait().map_err(|error| error.to_string())?;
                result.exit_code = status.code();
                return if status.success() { Ok(()) } else { Err(format!("The command failed ({status}).")) };
            }
            if Instant::now() >= deadline {
                result.exit_code = child.try_wait().ok().flatten().and_then(|status| status.code());
                drop(job);
                return Err(format!("The command timed out after {} seconds.", settings.timeout_seconds));
            }
            if !read {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    result.problem = execute().err();
    result.stdout = String::from_utf8_lossy(&stdout.bytes).into_owned();
    result.stderr = String::from_utf8_lossy(&stderr.bytes).into_owned();
    result.stdout_truncated = stdout.truncated;
    result.stderr_truncated = stderr.truncated;
    result
}
