//! Windows: every item is opened once, checked and deleted through that same handle, so
//! nothing can be put in its place in between. Links are opened themselves, not followed.

use eluslot_ports::{
    CreatedDirectory, CreatedFile, CreationCleanupPort, KeptItem, KeptReason, PortError,
};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// What `StdFileCommit` puts next to a file while it writes it.
const LOCK: &str = ".eluslot-lock";

#[derive(Debug, Default, Clone, Copy)]
pub struct StdCreationCleanup;

impl CreationCleanupPort for StdCreationCleanup {
    fn directory_identity(&self, path: &str) -> std::result::Result<String, PortError> {
        open_directory(path, FILE_GENERIC_READ)
            .and_then(|folder| identity(&folder))
            .map_err(|e| PortError::Io(e.to_string()))
    }

    fn remove_created(
        &self,
        directories: &[CreatedDirectory],
        files: &[CreatedFile],
    ) -> Vec<KeptItem> {
        let mut kept = Vec::new();
        // An open folder can be neither renamed nor replaced, and so can none above it.
        let mut open = Vec::new();
        for directory in directories {
            let folder = open_directory(&directory.path, FILE_GENERIC_READ | DELETE);
            match folder.and_then(|folder| Ok((identity(&folder)?, folder))) {
                Ok((found, folder)) if directory.identity.as_ref() == Some(&found) => {
                    open.push((directory.path.as_str(), folder));
                    continue;
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Ok(_) => kept.push(not_ours(&directory.path)),
                Err(e) => kept.push(failed(&directory.path, e)),
            }
            break;
        }
        for file in files {
            let folder = Path::new(&file.path).parent();
            if open.iter().any(|(path, _)| folder == Some(Path::new(path))) {
                remove_file(file, &mut kept);
            }
        }
        while let Some((path, folder)) = open.pop() {
            if let Err(e) = delete(&folder) {
                let mut others = foreign_entries(path, &kept);
                if others.is_empty() && !kept.iter().any(|k| is_below(&k.path, path)) {
                    others.push(failed(path, e));
                }
                kept.append(&mut others);
            }
        }
        kept
    }
}

fn not_ours(path: &str) -> KeptItem {
    KeptItem {
        path: path.to_owned(),
        reason: KeptReason::NotOurs,
    }
}

fn failed(path: &str, error: std::io::Error) -> KeptItem {
    KeptItem {
        path: path.to_owned(),
        reason: KeptReason::Failed {
            reason: error.to_string(),
        },
    }
}

fn is_below(path: &str, folder: &str) -> bool {
    Path::new(path).starts_with(folder)
}

/// What is directly in `folder` and not mentioned yet.
fn foreign_entries(folder: &str, kept: &[KeptItem]) -> Vec<KeptItem> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let paths = entries
        .flatten()
        .map(|entry| entry.path().to_string_lossy().into_owned());
    paths
        .filter(|path| !kept.iter().any(|k| is_below(&k.path, path)))
        .map(|path| not_ours(&path))
        .collect()
}

fn remove_file(file: &CreatedFile, kept: &mut Vec<KeptItem>) {
    let lock_path = format!("{}{LOCK}", file.path);
    // Whoever holds the lock is writing: then the file is not only ours any more.
    let lock = match open_file(&lock_path) {
        Ok(lock) => Some(lock),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return kept.push(failed(&lock_path, e)),
    };
    match open_file(&file.path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => kept.push(failed(&file.path, e)),
        Ok(mut found) => match read_single(&mut found) {
            Ok(Some(bytes)) if file.digest == Some(digest(&bytes)) => {
                if let Err(e) = delete(&found) {
                    kept.push(failed(&file.path, e));
                }
            }
            Ok(_) => kept.push(not_ours(&file.path)),
            Err(e) => kept.push(failed(&file.path, e)),
        },
    }
    if let Some(mut lock) = lock {
        match read_single(&mut lock) {
            Ok(Some(bytes)) if bytes.is_empty() => {
                if let Err(e) = delete(&lock) {
                    kept.push(failed(&lock_path, e));
                }
            }
            Ok(_) => kept.push(not_ours(&lock_path)),
            Err(e) => kept.push(failed(&lock_path, e)),
        }
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", eluslot_spec::packet::source_sha256(bytes))
}

fn open_directory(path: &str, access: u32) -> Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// With nobody else reading, writing or deleting it meanwhile.
fn open_file(path: &str) -> Result<File> {
    OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// The content, or `None` for a folder, a link, or a file that has a second name.
fn read_single(file: &mut File) -> Result<Option<Vec<u8>>> {
    let info = information(file)?;
    let special = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT;
    if info.dwFileAttributes & special != 0 || info.nNumberOfLinks != 1 {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn identity(folder: &File) -> Result<String> {
    let info = information(folder)?;
    let special = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT;
    if info.dwFileAttributes & special != FILE_ATTRIBUTE_DIRECTORY {
        return Err(std::io::Error::other("not an ordinary folder"));
    }
    let created = info.ftCreationTime;
    Ok(format!(
        "{:x}-{:x}-{:x}-{:x}-{:x}",
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        created.dwHighDateTime,
        created.dwLowDateTime
    ))
}

#[allow(unsafe_code)]
fn information(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    // SAFETY: plain data that the call fills in; the handle is open for as long as `file`.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(info)
}

/// Takes effect when the handle is closed. A folder has to be empty.
#[allow(unsafe_code)]
fn delete(file: &File) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let size = std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32;
    let info = std::ptr::from_ref(&info).cast();
    // SAFETY: `info` is what this class expects and outlives the call.
    let done = unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo, info, size)
    };
    if done == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
