//! Restrict backup data before writing any journal contents. Native calls are
//! contained here; the existing source file's metadata is never replaced.
use super::*;
#[cfg(windows)]
pub(super) fn protect(root: &Dir) -> io::Result<()> {
    use cap_std::fs::OpenOptionsExt;
    use std::{os::windows::io::AsRawHandle, ptr};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SE_FILE_OBJECT,
                SetSecurityInfo,
            },
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
            PROTECTED_DACL_SECURITY_INFORMATION,
        },
        Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, READ_CONTROL, WRITE_DAC},
    };
    let mut options = OpenOptions::new();
    options
        .read(true)
        .access_mode(READ_CONTROL | WRITE_DAC)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    let directory = root.open_with(CONTROL, &options)?.into_std();
    // Protected DACL: the object owner and Local System; both propagate to new
    // children. No source is placed under the directory until this succeeds.
    let text: Vec<u16> = "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)\0"
        .encode_utf16()
        .collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: text is a live NUL-terminated UTF-16 constant, revision is 1,
    // and descriptor points to valid caller-owned output storage.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let result = (|| {
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl = ptr::null_mut();
        // SAFETY: successful conversion owns a valid security descriptor until
        // LocalFree below; all outputs are initialized writable stack storage.
        if unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        if present == 0 || dacl.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "private journal DACL is absent",
            ));
        }
        // SAFETY: directory retains its native handle, dacl belongs to the live
        // descriptor, and null owner/group/SACL pointers are excluded by flags.
        let error = unsafe {
            SetSecurityInfo(
                directory.as_raw_handle().cast(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null(),
            )
        };
        if error == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(error as i32))
        }
    })();
    // SAFETY: the conversion API explicitly allocates descriptor with LocalAlloc;
    // it is no longer borrowed and is freed once, on success and failure paths.
    unsafe {
        LocalFree(descriptor);
    }
    result
}
#[cfg(unix)]
pub(super) fn protect(root: &Dir) -> io::Result<()> {
    use cap_std::fs::PermissionsExt;
    root.set_permissions(CONTROL, cap_std::fs::Permissions::from_mode(0o700))
}
#[cfg(not(any(windows, unix)))]
pub(super) fn protect(_root: &Dir) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "private edit journal unsupported on this host",
    ))
}
