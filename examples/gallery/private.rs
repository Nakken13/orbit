//! A folder that other accounts of the computer cannot use, at a path that they can guess.
//!
//! The windows run a program and read settings from there, and the public folder it is in lets
//! every account change what it holds.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    CheckTokenMembership, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;

/// Full access for the owner of each file, and nothing inherited from the folder around it.
const OWNER_ONLY: &str = "D:P(A;OICI;FA;;;OW)";

/// Creates the folder, or accepts the one that an earlier call created. The error for any other
/// folder is `AlreadyExists`.
pub fn create(dir: &Path) -> io::Result<()> {
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let rights: Vec<u16> = OWNER_ONLY.encode_utf16().chain([0]).collect();
    // SAFETY: strings end with zero, out-parameters are valid, the descriptor is freed once.
    let error = unsafe {
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 0,
        };
        let descriptor = &mut attributes.lpSecurityDescriptor;
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rights.as_ptr(),
            SDDL_REVISION_1,
            descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let made = CreateDirectoryW(path.as_ptr(), &attributes) != 0;
        let error = io::Error::last_os_error();
        LocalFree(attributes.lpSecurityDescriptor);
        if made {
            return Ok(());
        }
        error
    };
    if error.kind() != io::ErrorKind::AlreadyExists {
        return Err(error);
    }
    // A link could lead to a folder of this user that has nothing to do with the gallery.
    if std::fs::symlink_metadata(dir)?.is_dir() && is_own(&path)? {
        return Ok(());
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "this folder is a link, or other accounts may use it"))
}

/// Whether the folder has the owner and the rights that `create` gives.
fn is_own(path: &[u16]) -> io::Result<bool> {
    let (mut owner, mut descriptor, mut text) = (null_mut(), null_mut(), null_mut());
    let (mut length, mut own) = (0, 0);
    // SAFETY: the path ends with zero, `owner` points into the descriptor, `text` holds `length`
    // characters, and both allocations are freed once, last.
    unsafe {
        let result = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        // The account itself, or the administrators when running as one.
        let known = CheckTokenMembership(null_mut(), owner, &mut own) != 0
            && ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                &mut length,
            ) != 0;
        let error = io::Error::last_os_error();
        let rights = if known {
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length as usize))
        } else {
            String::new()
        };
        LocalFree(text.cast());
        LocalFree(descriptor);
        if !known {
            return Err(error);
        }
        Ok(own != 0 && rights.trim_end_matches('\0') == OWNER_ONLY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_of_this_user_is_accepted() {
        let dir = std::env::temp_dir().join(format!("orbit-private-{}", orbit::platform::uuid_v4()));
        create(&dir).unwrap();
        create(&dir).unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/file"), "x").unwrap();
        assert_eq!(std::fs::read(dir.join("sub/file")).unwrap(), b"x");
        // Nobody but the owner is named in the rights, of the folder and of what is inside.
        for path in [dir.clone(), dir.join("sub/file")] {
            let rights = std::process::Command::new("icacls").arg(&path).output().unwrap().stdout;
            let rights = String::from_utf8_lossy(&rights).into_owned();
            assert_eq!(rights.matches(":(").count(), 1, "{rights}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
        // One that anybody may have filled, although it belongs to this user.
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(create(&dir).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        std::fs::remove_dir(&dir).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        assert_eq!(create(Path::new(&system)).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }
}
