//! Keys for servers, in the credential store of Windows. Only the same user can read them.

use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR, Result};

fn target(name: &str) -> HSTRING {
    HSTRING::from(format!("Bulkferry/{name}"))
}

pub fn read(name: &str) -> Option<String> {
    let mut found = std::ptr::null_mut();
    // SAFETY: after success, `found` points to one entry, whose bytes are copied before it is freed.
    unsafe {
        CredReadW(&target(name), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let entry = &*found;
        let bytes = std::slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize).to_vec();
        CredFree(found.cast());
        String::from_utf8(bytes).ok()
    }
}

pub fn write(name: &str, secret: Option<&str>) -> Result<()> {
    let target = target(name);
    let Some(secret) = secret else {
        // SAFETY: only a name goes in.
        let result = unsafe { CredDeleteW(&target, CRED_TYPE_GENERIC, None) };
        return result.or_else(|error| {
            if error.code() == ERROR_NOT_FOUND.to_hresult() {
                Ok(())
            } else {
                Err(error)
            }
        });
    };
    let (mut name, mut user) = (target.to_vec(), HSTRING::from("Bulkferry").to_vec());
    name.push(0);
    user.push(0);
    let mut secret = secret.as_bytes().to_vec();
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        // It stays on this computer.
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: all pointers lead to buffers that live until the call returns.
    unsafe { CredWriteW(&entry, 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_and_removed() {
        let name = format!("test-{}", std::process::id());
        write(&name, Some("bsd_first")).unwrap();
        write(&name, Some("bsd_second")).unwrap();
        assert_eq!(read(&name).as_deref(), Some("bsd_second"));
        write(&name, None).unwrap();
        assert_eq!(read(&name), None);
        write(&name, None).unwrap();
    }
}
