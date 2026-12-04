//! ConPTY + Job Object. **Solo compilado en la Fase 1A**: no hay equipo Windows aquí.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::{PtySize, SpawnOptions, TerminateReport};

pub struct PtyReader(File);
pub struct PtyWriter(File);

impl Read for PtyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            // ERROR_BROKEN_PIPE: la consola se cerró.
            Err(e) if e.raw_os_error() == Some(109) => Ok(0),
            r => r,
        }
    }
}

impl Write for PtyWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub struct Pty {
    hpc: HPCON,
    job: OwnedHandle,
    process: OwnedHandle,
    pid: u32,
    input: File,
    output: File,
    exit: Option<u32>,
}

// Los handles son del proceso y se pueden usar desde cualquier hilo.
unsafe impl Send for Pty {}

fn coord(s: PtySize) -> COORD {
    COORD { X: s.cols as i16, Y: s.rows as i16 }
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Línea de órdenes con las reglas de comillas de `CommandLineToArgvW`.
fn command_line(opts: &SpawnOptions) -> Vec<u16> {
    let mut s = String::new();
    for (i, a) in std::iter::once(&opts.program).chain(opts.args.iter()).enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let a = a.to_string_lossy();
        if !a.is_empty() && !a.contains([' ', '\t', '"']) {
            s.push_str(&a);
            continue;
        }
        s.push('"');
        let mut backslashes = 0;
        for c in a.chars() {
            match c {
                '\\' => backslashes += 1,
                '"' => {
                    s.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                    s.push('"');
                    backslashes = 0;
                }
                c => {
                    s.extend(std::iter::repeat_n('\\', backslashes));
                    s.push(c);
                    backslashes = 0;
                }
            }
        }
        s.extend(std::iter::repeat_n('\\', backslashes * 2));
        s.push('"');
    }
    wide(OsStr::new(&s))
}

fn env_block(opts: &SpawnOptions) -> Vec<u16> {
    let mut block = Vec::new();
    for (k, v) in opts.final_env() {
        block.extend(k.encode_wide());
        block.push('=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

impl Pty {
    pub fn spawn(opts: &SpawnOptions) -> io::Result<Pty> {
        unsafe {
            let (mut in_read, mut in_write): (HANDLE, HANDLE) = (ptr::null_mut(), ptr::null_mut());
            let (mut out_read, mut out_write): (HANDLE, HANDLE) = (ptr::null_mut(), ptr::null_mut());
            if CreatePipe(&mut in_read, &mut in_write, ptr::null(), 0) == 0 || CreatePipe(&mut out_read, &mut out_write, ptr::null(), 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut hpc: HPCON = 0;
            let hr = CreatePseudoConsole(coord(opts.size), in_read, out_write, 0, &mut hpc);
            CloseHandle(in_read);
            CloseHandle(out_write);
            if hr < 0 {
                return Err(io::Error::from_raw_os_error(hr));
            }

            let job = CreateJobObjectW(ptr::null(), ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits as *const _ as *const _, std::mem::size_of_val(&limits) as u32) == 0 {
                return Err(io::Error::last_os_error());
            }

            let mut size = 0usize;
            InitializeProcThreadAttributeList(ptr::null_mut(), 2, 0, &mut size);
            let mut buf = vec![0u8; size];
            let list = buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            if InitializeProcThreadAttributeList(list, 2, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let hpc_value = hpc;
            let job_value = job;
            let ok = UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, hpc_value as *const _, std::mem::size_of::<HPCON>(), ptr::null_mut(), ptr::null())
                != 0
                && UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_JOB_LIST as usize, &job_value as *const _ as *const _, std::mem::size_of::<HANDLE>(), ptr::null_mut(), ptr::null())
                    != 0;
            if !ok {
                let e = io::Error::last_os_error();
                DeleteProcThreadAttributeList(list);
                return Err(e);
            }

            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            // Sin heredar la E/S estándar de la app: el hijo usa solo la consola.
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = list;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmdline = command_line(opts);
            let env = env_block(opts);
            let cwd = opts.cwd.as_ref().map(|d| wide(d.as_os_str()));
            let created = CreateProcessW(
                ptr::null(),
                cmdline.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr() as *const _,
                cwd.as_ref().map_or(ptr::null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            );
            DeleteProcThreadAttributeList(list);
            if created == 0 {
                return Err(io::Error::last_os_error());
            }
            CloseHandle(pi.hThread);
            Ok(Pty {
                hpc,
                job: OwnedHandle::from_raw_handle(job as RawHandle),
                process: OwnedHandle::from_raw_handle(pi.hProcess as RawHandle),
                pid: pi.dwProcessId,
                input: File::from_raw_handle(in_write as RawHandle),
                output: File::from_raw_handle(out_read as RawHandle),
                exit: None,
            })
        }
    }

    pub fn reader(&self) -> io::Result<PtyReader> {
        Ok(PtyReader(self.output.try_clone()?))
    }

    pub fn writer(&self) -> io::Result<PtyWriter> {
        Ok(PtyWriter(self.input.try_clone()?))
    }

    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        let hr = unsafe { ResizePseudoConsole(self.hpc, coord(size)) };
        if hr < 0 { Err(io::Error::from_raw_os_error(hr)) } else { Ok(()) }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn session_id(&self) -> u32 {
        self.pid
    }

    pub fn tty_name(&self) -> &str {
        "conpty"
    }

    pub fn foreground_pgrp(&self) -> Option<u32> {
        None
    }

    fn raw_process(&self) -> HANDLE {
        use std::os::windows::io::AsRawHandle;
        self.process.as_raw_handle() as HANDLE
    }

    fn raw_job(&self) -> HANDLE {
        use std::os::windows::io::AsRawHandle;
        self.job.as_raw_handle() as HANDLE
    }

    pub fn try_wait(&mut self) -> io::Result<Option<u32>> {
        if self.exit.is_none() && unsafe { WaitForSingleObject(self.raw_process(), 0) } == WAIT_OBJECT_0 {
            let mut code = 0u32;
            unsafe { GetExitCodeProcess(self.raw_process(), &mut code) };
            self.exit = Some(code);
        }
        Ok(self.exit)
    }

    /// Procesos que siguen en el Job del panel.
    pub fn job_processes(&self) -> Vec<u32> {
        unsafe {
            let mut buf = vec![0usize; 2 + 1024];
            let ok = QueryInformationJobObject(self.raw_job(), JobObjectBasicProcessIdList, buf.as_mut_ptr() as *mut _, (buf.len() * std::mem::size_of::<usize>()) as u32, ptr::null_mut());
            if ok == 0 {
                return Vec::new();
            }
            let list = &*(buf.as_ptr() as *const JOBOBJECT_BASIC_PROCESS_ID_LIST);
            let n = list.NumberOfProcessIdsInList as usize;
            std::slice::from_raw_parts(list.ProcessIdList.as_ptr(), n.min(1024)).iter().map(|p| *p as u32).collect()
        }
    }

    /// Cierre: `ClosePseudoConsole` (los clientes reciben CTRL_CLOSE), espera y
    /// `TerminateJobObject`.
    pub fn terminate(&mut self, grace: Duration) -> TerminateReport {
        let start = Instant::now();
        let mut report = TerminateReport { initial: self.job_processes(), ..Default::default() };
        unsafe { ClosePseudoConsole(self.hpc) };
        self.hpc = 0;
        while Instant::now() < start + grace && !self.job_processes().is_empty() {
            std::thread::sleep(Duration::from_millis(20));
        }
        let left = self.job_processes();
        if !left.is_empty() {
            unsafe { TerminateJobObject(self.raw_job(), 1) };
            report.killed = left;
        }
        let _ = self.try_wait();
        report.survivors = self.job_processes();
        report.elapsed = start.elapsed();
        report
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if self.hpc != 0 {
            unsafe { ClosePseudoConsole(self.hpc) };
        }
        // Al cerrarse el último handle del Job, KILL_ON_JOB_CLOSE termina todo lo que contiene.
    }
}
