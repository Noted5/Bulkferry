//! Who made a pipe.
#![allow(unsafe_code)]

use std::io::{Error, Result};
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_OWNER, TOKEN_QUERY,
    TOKEN_USER, TokenOwner, TokenUser,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Whether this account made it. An administrator's program makes things in the name of all administrators.
pub fn is_own(pipe: BorrowedHandle<'_>) -> Result<bool> {
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    let mut token = HANDLE::default();
    // SAFETY: the handle is open for the whole call. `owner` points into `descriptor`, which is freed at the end.
    // The buffers are aligned for the structures that Windows writes into them, and so large that every SID fits.
    unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        )
        .ok()?;
        let same = OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).and_then(|()| {
            let (mut user, mut usual, mut length) = ([0_u64; 32], [0_u64; 32], 0);
            let size = size_of_val(&user) as u32;
            GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast()), size, &mut length)?;
            GetTokenInformation(token, TokenOwner, Some(usual.as_mut_ptr().cast()), size, &mut length)?;
            let user = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let usual = (*usual.as_ptr().cast::<TOKEN_OWNER>()).Owner;
            Ok([user, usual].into_iter().any(|sid| EqualSid(sid, owner).is_ok()))
        });
        if !token.is_invalid() {
            _ = CloseHandle(token);
        }
        LocalFree(Some(HLOCAL(descriptor.0)));
        same.map_err(Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use interprocess::local_socket::prelude::*;
    use std::os::windows::io::AsHandle as _;

    #[test]
    fn only_pipes_of_this_account_count() {
        // This one belongs to Windows, and everybody may open it.
        let other = std::fs::File::options()
            .read(true)
            .write(true)
            .open(r"\\.\pipe\lsass")
            .unwrap();
        // Windows makes it in the name of all administrators. Only they may open the disk itself.
        let administrator = std::fs::File::open(r"\\.\PhysicalDrive0").is_ok();
        assert_eq!(is_own(other.as_handle()).unwrap(), administrator);

        let folder = std::env::temp_dir().join(format!("bulkshare-owner-{}", std::process::id()));
        let _listener = crate::listener(&folder).unwrap().create_sync().unwrap();
        let own = interprocess::local_socket::Stream::connect(crate::name(&folder).unwrap()).unwrap();
        let interprocess::local_socket::Stream::NamedPipe(own) = &own;
        assert!(is_own(own.inner().as_handle()).unwrap());
    }
}
