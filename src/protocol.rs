use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) static CHINESE: AtomicBool = AtomicBool::new(false);
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if CHINESE.load(Ordering::Relaxed) {
        zh
    } else {
        en
    }
}

pub(crate) fn send(value: Value) -> Result<()> {
    let data = serde_json::to_vec(&value)?;
    let mut out = io::stdout().lock();
    write!(out, "Content-Length: {}\r\n\r\n", data.len())?;
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
}
pub(crate) fn receive(input: &mut impl BufRead) -> Result<Option<Value>> {
    let mut n = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                n = Some(value.trim().parse::<usize>()?)
            }
        }
    }
    let len = n.context("Missing message length")?;
    ensure!((1..=16 * 1024 * 1024).contains(&len));
    let mut raw = vec![0; len];
    input.read_exact(&mut raw)?;
    Ok(Some(serde_json::from_slice(&raw)?))
}
pub(crate) fn notify(tab: u64, method: &str, mut args: Value) -> Result<()> {
    args["tab"] = tab.into();
    args["page"] = "audio".into();
    send(json!({"jsonrpc":"2.0","method":format!("winc/{method}"),"params":args}))
}

// Preserve the host's pre-created inode. Do not follow links, create, or truncate files.
#[cfg(unix)]
pub(crate) fn write_frame(path: &Path, data: &[u8]) -> Result<()> {
    use std::ffi::CString;
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
    };
    ensure!(path.is_absolute());
    let dir = path.parent().context("No frame directory")?;
    ensure!(dir
        .file_name()
        .is_some_and(|n| n.as_bytes().starts_with(b"winc-view-")));
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir)?;
    let metadata = folder.metadata()?;
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let owner = unsafe { libc::geteuid() };
    ensure!(metadata.uid() == owner && metadata.mode() & 0o077 == 0);
    let name = CString::new(path.file_name().context("Missing name")?.as_bytes())?;
    // SAFETY: the parent descriptor and NUL-terminated basename are live for this call.
    let fd = unsafe {
        libc::openat(
            folder.as_raw_fd(),
            name.as_ptr(),
            libc::O_WRONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    ensure!(fd >= 0);
    // SAFETY: openat returned a fresh descriptor. The File is its sole owner.
    let mut file = unsafe { File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.uid() == owner && meta.len() == 0 && meta.nlink() == 1);
    file.write_all(data)?;
    Ok(())
}
