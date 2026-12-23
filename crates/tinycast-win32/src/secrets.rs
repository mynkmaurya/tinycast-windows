use crate::dpi::to_wide_null;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::LocalFree;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
};

pub fn credential_target(scope: &str, account: &str) -> String {
    format!("tinycast.{scope}/{account}")
}

/// Stores a secret UTF-8 string in Windows Credential Manager (replaces Apple Keychain `SecItemAdd/Update`).
pub fn set_secret(scope: &str, account: &str, secret: &str) -> Result<(), String> {
    let target = to_wide_null(&credential_target(scope, account));
    let user = to_wide_null(account);
    let mut bytes = secret.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr() as *mut u16),
        UserName: PWSTR(user.as_ptr() as *mut u16),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&cred, 0).map_err(|e| format!("CredWriteW failed: {e}")) }
}

pub fn get_secret(scope: &str, account: &str) -> Result<Option<String>, String> {
    let target = to_wide_null(&credential_target(scope, account));
    unsafe {
        let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
        if CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0, &mut pcred).is_err() {
            return Ok(None);
        }
        let slice = std::slice::from_raw_parts(
            (*pcred).CredentialBlob,
            (*pcred).CredentialBlobSize as usize,
        );
        let value = String::from_utf8(slice.to_vec()).map_err(|e| e.to_string())?;
        CredFree(pcred as *const _);
        Ok(Some(value))
    }
}

pub fn delete_secret(scope: &str, account: &str) -> Result<(), String> {
    let target = to_wide_null(&credential_target(scope, account));
    unsafe {
        let _ = CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0);
        Ok(())
    }
}

/// Protects arbitrary bytes with current-user Windows DPAPI (`CryptProtectData`).
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&in_blob, None, None, None, None, 0, &mut out_blob)
            .map_err(|e| format!("CryptProtectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let copy = slice.to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as *mut _));
        Ok(copy)
    }
}

pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&in_blob, None, None, None, None, 0, &mut out_blob)
            .map_err(|e| format!("CryptUnprotectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let copy = slice.to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as *mut _));
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrips_and_cred_store_roundtrips() {
        let encrypted = dpapi_protect(b"tinycast-secret").unwrap();
        assert_ne!(encrypted, b"tinycast-secret");
        assert_eq!(dpapi_unprotect(&encrypted).unwrap(), b"tinycast-secret");

        set_secret("test-scope", "unit-account", "sk-test-123456").unwrap();
        assert_eq!(
            get_secret("test-scope", "unit-account").unwrap().as_deref(),
            Some("sk-test-123456")
        );
        delete_secret("test-scope", "unit-account").unwrap();
        assert_eq!(get_secret("test-scope", "unit-account").unwrap(), None);
    }
}
