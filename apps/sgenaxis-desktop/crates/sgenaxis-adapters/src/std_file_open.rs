//! [`FileOpenPort`] through the open function of the operating system.

#[cfg(windows)]
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::Path;

use eluslot_ports::{FileOpenPort, PortError};

/// Opens a file with the application registered for its type.
#[derive(Debug, Default, Clone, Copy)]
pub struct StdFileOpen;

impl FileOpenPort for StdFileOpen {
    fn open_file(&self, path: &str) -> Result<(), PortError> {
        let path = Path::new(path);
        if !path.is_absolute() || path.as_os_str().as_encoded_bytes().contains(&0) {
            return Err(PortError::InvalidPath("an absolute path is needed".into()));
        }
        let found = std::fs::metadata(path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => PortError::NotFound("there is no such file".into()),
            _ => PortError::Io(e.to_string()),
        })?;
        if !found.is_file() {
            return Err(PortError::InvalidPath("the path is not a file".into()));
        }
        system_open(path)
    }
}

/// `ShellExecuteExW` with the path as its own argument, without parameters.
#[cfg(windows)]
#[allow(unsafe_code)]
fn system_open(path: &Path) -> Result<(), PortError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let file: Vec<u16> = shell_form(path)?.encode_wide().chain([0]).collect();
    // SAFETY: every field that is not set below is allowed to be zero.
    let mut call: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    call.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // The call is complete when it returns, and an error comes back to the caller.
    call.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    call.lpFile = file.as_ptr();
    call.nShow = SW_SHOWNORMAL;
    // SAFETY: `file` ends with 0 and lives longer than the call; COM is closed only when
    // this very call opened it.
    let opened = unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let opened = ShellExecuteExW(&mut call);
        if com >= 0 {
            CoUninitialize();
        }
        opened
    };
    if opened != 0 {
        return Ok(());
    }
    let reason = std::io::Error::from_raw_os_error(system_code(call.hInstApp as isize as i32));
    Err(PortError::Io(reason.to_string()))
}

/// The error number of the open function as an error number of the system.
#[cfg(windows)]
fn system_code(code: i32) -> i32 {
    match code {
        // SE_ERR_SHARE → ERROR_SHARING_VIOLATION
        26 => 32,
        // SE_ERR_ASSOCINCOMPLETE, SE_ERR_NOASSOC → ERROR_NO_ASSOCIATION
        27 | 31 => 1155,
        // SE_ERR_DDETIMEOUT, SE_ERR_DDEFAIL, SE_ERR_DDEBUSY → ERROR_DDE_FAIL
        28..=30 => 1156,
        // SE_ERR_DLLNOTFOUND → ERROR_DLL_NOT_FOUND
        32 => 1157,
        // The others are error numbers of the system already.
        other => other,
    }
}

/// Longest path, with the closing 0, that every application reads.
#[cfg(windows)]
const MAX_PATH: usize = 260;

/// The form of the path that the open function and the applications read: without `\\?\`,
/// and with the short names of the folders when it is too long. A file that has no such
/// form is an error.
#[cfg(windows)]
fn shell_form(path: &Path) -> Result<OsString, PortError> {
    use std::os::windows::ffi::OsStrExt;

    let refused = || PortError::InvalidPath("the system cannot open a file by this name".into());
    let same_file = |form: &OsString| match (std::fs::canonicalize(form), path.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    let form: OsString = usual_form(path.to_str().ok_or_else(refused)?).into();
    if !same_file(&form) {
        return Err(refused());
    }
    if form.encode_wide().count() < MAX_PATH {
        return Ok(form);
    }
    let resolved = path.canonicalize().map_err(|_| refused())?;
    let short = match (resolved.parent().and_then(short_name), resolved.file_name()) {
        (Some(folder), Some(name)) => Path::new(&folder).join(name).into_os_string(),
        _ => form,
    };
    if short.encode_wide().count() < MAX_PATH && same_file(&short) {
        Ok(short)
    } else {
        Err(PortError::InvalidPath(
            "the path is too long for other applications; move the project to a shorter folder"
                .into(),
        ))
    }
}

/// The path without `\\?\`.
#[cfg(windows)]
fn usual_form(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_string(),
    }
}

/// The folder by its short names, where the disk has them.
#[cfg(windows)]
#[allow(unsafe_code)]
fn short_name(folder: &Path) -> Option<OsString> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut short = vec![0u16; folder.len() + 1];
    // SAFETY: `folder` ends with 0; the size given is the size of `short`.
    let written =
        unsafe { GetShortPathNameW(folder.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    let short = String::from_utf16(short.get(..written as usize)?).ok()?;
    (written > 0).then(|| usual_form(&short).into())
}

#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(all(unix, not(target_os = "macos")))]
const OPENER: &str = "xdg-open";

#[cfg(unix)]
fn system_open(path: &Path) -> Result<(), PortError> {
    std::process::Command::new(OPENER)
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|e| PortError::Process(e.to_string()))
}

#[cfg(not(any(windows, unix)))]
fn system_open(_path: &Path) -> Result<(), PortError> {
    Err(PortError::Other(
        "opening a file is not supported on this system".into(),
    ))
}

#[cfg(all(test, windows))]
mod tests {
    use std::os::windows::ffi::OsStrExt;

    use super::*;

    struct TempFolder(std::path::PathBuf);
    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_long_path_gets_a_form_that_applications_read() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = TempFolder(base.join(format!("eluslot-long-form-{}", std::process::id())));
        let mut folder = base.0.clone();
        for _ in 0..12 {
            folder.push("長資料夾 long name R&D 100%");
        }
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("index.html");
        std::fs::write(&file, "").unwrap();
        assert!(file.as_os_str().len() > MAX_PATH);
        match shell_form(&file) {
            Ok(form) => {
                assert!(form.encode_wide().count() < MAX_PATH);
                assert_eq!(Path::new(&form).canonicalize().unwrap(), file);
            }
            // A disk without short names has no such form, and the reason says so.
            Err(error) => {
                assert!(short_name(&folder).map_or(true, |s| s.encode_wide().count() >= MAX_PATH));
                assert!(error.to_string().contains("too long"), "{error}");
            }
        }
    }

    #[test]
    fn a_path_of_usual_length_keeps_its_name() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = TempFolder(base.join(format!("eluslot-usual R&D 100% {}", std::process::id())));
        std::fs::create_dir(&base.0).unwrap();
        let file = base.0.join("index.html");
        std::fs::write(&file, "").unwrap();
        let usual = usual_form(file.to_str().unwrap());
        assert_eq!(shell_form(&file).unwrap(), usual.as_str());
        assert!(!usual.starts_with(r"\\?"));
    }

    #[test]
    fn a_name_without_a_usual_form_is_an_error() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = TempFolder(base.join(format!("eluslot-no-form-{}", std::process::id())));
        std::fs::create_dir(&base.0).unwrap();
        // The usual form drops the last dot, which is another file.
        let file = base.0.join("page.html.");
        std::fs::write(&file, "").unwrap();
        std::fs::write(base.0.join("page.html"), "").unwrap();
        let error = shell_form(&file).unwrap_err().to_string();
        assert!(error.contains("by this name"), "{error}");
    }

    #[test]
    fn the_error_numbers_give_a_reason() {
        for (code, system) in [(2, 2), (3, 3), (5, 5), (26, 32), (31, 1155), (30, 1156)] {
            assert_eq!(system_code(code), system);
        }
    }
}
