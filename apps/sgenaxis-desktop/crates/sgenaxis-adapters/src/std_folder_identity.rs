//! PD-SETTINGS-LIVE-SWITCH-01: which folder is at a path now, as the file system knows it.

use std::fs::Metadata;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

fn check_folder(about: &Metadata) -> Result<()> {
    match about.is_dir() {
        true => Ok(()),
        false => Err(Error::new(ErrorKind::Other, "not a folder")),
    }
}

/// Volume serial number and file ID.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn folder_identity(path: &Path) -> Result<String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO,
    };
    // Without any access to what is in it, and nobody else is kept from using it.
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    check_folder(&file.metadata()?)?;
    let size = std::mem::size_of::<FILE_ID_INFO>() as u32;
    // SAFETY: plain data that the calls fill in; the handle is open for as long as `file`.
    let mut id: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    let into = std::ptr::from_mut(&mut id).cast();
    if unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), FileIdInfo, into, size) } != 0 {
        let number = u128::from_le_bytes(id.FileId.Identifier);
        return Ok(format!("id:{:x}:{number:x}", id.VolumeSerialNumber));
    }
    // Some file systems only have the older, shorter number.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(Error::last_os_error());
    }
    let number = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    Ok(format!("index:{:x}:{number:x}", info.dwVolumeSerialNumber))
}

/// Device and inode. Linux gives the inode of a deleted folder to a new one, so there the time
/// at which it was made is added if it is known.
#[cfg(unix)]
pub(crate) fn folder_identity(path: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let about = std::fs::metadata(path)?;
    check_folder(&about)?;
    let made = match cfg!(target_os = "linux") {
        true => about.created().ok(),
        false => None,
    };
    let made = made.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    let made = made.map_or(0, |since| since.as_nanos());
    Ok(format!(
        "inode:{:x}:{:x}:{made:x}",
        about.dev(),
        about.ino()
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use eluslot_ports::{FileSystemPort, PortError};

    use super::*;
    use crate::StdFileSystem;

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("eluslot-folder-id-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn folder(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir(&path).unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn id(path: &Path) -> String {
        StdFileSystem::new()
            .folder_identity(path.to_str().unwrap())
            .unwrap()
    }

    fn link(link: &Path, real: &Path) {
        #[cfg(windows)]
        {
            let mut command = std::process::Command::new("cmd");
            let done = command
                .args(["/c", "mklink", "/J"])
                .args([link, real])
                .output();
            assert!(done.unwrap().status.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(real, link).unwrap();
    }

    fn unlink(link: &Path) {
        #[cfg(windows)]
        fs::remove_dir(link).unwrap();
        #[cfg(unix)]
        fs::remove_file(link).unwrap();
    }

    #[test]
    fn work_in_a_folder_does_not_change_it() {
        let temp = Temp::new();
        let project = temp.folder("project");
        let before = id(&project);
        fs::create_dir(project.join("src")).unwrap();
        fs::write(project.join("src/a.txt"), b"a").unwrap();
        fs::rename(project.join("src/a.txt"), project.join("b.txt")).unwrap();
        fs::write(project.join("b.txt"), b"more").unwrap();
        fs::remove_dir(project.join("src")).unwrap();
        assert_eq!(id(&project), before);
        // Written in another way, and under another name, it is the same folder.
        assert_eq!(id(&project.join("")), before);
        #[cfg(windows)]
        assert_eq!(
            id(Path::new(&project.to_str().unwrap().to_uppercase())),
            before
        );
        fs::rename(&project, temp.0.join("moved")).unwrap();
        assert_eq!(id(&temp.0.join("moved")), before);
    }

    #[test]
    fn another_folder_at_the_same_path_is_another_one() {
        let temp = Temp::new();
        let project = temp.folder("project");
        let first = id(&project);
        fs::rename(&project, temp.0.join("old")).unwrap();
        temp.folder("project");
        let second = id(&project);
        assert_ne!(first, second);
        fs::remove_dir(&project).unwrap();
        // A little later, as the clock of the file system is not exact.
        std::thread::sleep(std::time::Duration::from_millis(50));
        temp.folder("project");
        let third = id(&project);
        assert!(
            third != first && third != second,
            "{first} {second} {third}"
        );
    }

    #[test]
    fn a_link_is_the_folder_to_which_it_leads_now() {
        let temp = Temp::new();
        let (one, two, project) = (
            temp.folder("one"),
            temp.folder("two"),
            temp.0.join("project"),
        );
        link(&project, &one);
        assert_eq!(id(&project), id(&one));
        unlink(&project);
        link(&project, &two);
        assert_eq!(id(&project), id(&two));
        assert_ne!(id(&one), id(&two));
        fs::remove_dir(&two).unwrap();
        StdFileSystem::new()
            .folder_identity(project.to_str().unwrap())
            .unwrap_err();
        unlink(&project);
    }

    #[test]
    fn what_is_not_a_folder_has_no_identity() {
        let temp = Temp::new();
        let file = temp.0.join("file");
        fs::write(&file, b"").unwrap();
        let of = |path: &Path| StdFileSystem::new().folder_identity(path.to_str().unwrap());
        assert!(matches!(of(&file), Err(PortError::Io(_))));
        assert!(matches!(
            of(&temp.0.join("gone")),
            Err(PortError::NotFound(_))
        ));
    }
}
