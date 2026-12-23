//! Keys in the Windows Credential Manager, so nobody has to set environment variables or write a key in a file.
//! They are stored under `harewire:NAME` for this Windows user. An environment variable of that name goes first.

use std::ptr::null_mut;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};

fn target(name: &str) -> Vec<u16> {
    format!("harewire:{name}\0").encode_utf16().collect()
}

pub fn valid_name(name: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.is_empty() && name.len() <= 64 && name.chars().all(ok) && !name.starts_with(|c: char| c.is_ascii_digit())
}

pub fn stored(name: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    unsafe {
        let mut found: *mut CREDENTIALW = null_mut();
        if CredReadW(target(name).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts((*found).CredentialBlob, (*found).CredentialBlobSize as usize);
        let key = String::from_utf8(bytes.to_vec()).ok();
        CredFree(found.cast());
        key
    }
}

pub fn store(name: &str, key: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("`{name}` cannot be the name of a key: use letters, digits and _"));
    }
    let (mut target, mut user, mut bytes) =
        (target(name), "harewire\0".encode_utf16().collect::<Vec<_>>(), key.as_bytes().to_vec());
    let ok = unsafe {
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..std::mem::zeroed()
        };
        CredWriteW(&credential, 0)
    };
    match ok {
        0 => Err(format!("Windows did not store the key: {}", std::io::Error::last_os_error())),
        _ => Ok(()),
    }
}

/// False if there was none.
pub fn forget(name: &str) -> bool {
    valid_name(name) && unsafe { CredDeleteW(target(name).as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
}

/// Is it there, wherever it comes from?
pub fn has(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.trim().is_empty()) || stored(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_can_be_kept_and_forgotten() {
        let name = format!("HAREWIRE_SELFTEST_{}", std::process::id());
        assert_eq!(stored(&name), None);
        store(&name, "not-a-real-key æ").unwrap();
        assert_eq!(stored(&name).as_deref(), Some("not-a-real-key æ"));
        assert!(forget(&name) && !forget(&name));
        assert_eq!(stored(&name), None);
        for bad in ["", "a b", "a-b", "1A", "sk-abc", "A\0B"] {
            assert!(store(bad, "x").is_err() && stored(bad).is_none(), "{bad:?}");
        }
    }
}
