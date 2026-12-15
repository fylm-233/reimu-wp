//! App-owned session storage. Credentials are never logged or serialized as plaintext.
use std::{
    io,
    path::{Path, PathBuf},
};
const ENTROPY: &[u8] = b"reimu-wp:netease-session:v1";
pub fn location() -> PathBuf {
    crate::library_store::location().with_extension("session.bin")
}
pub fn save(cookie: &str) -> io::Result<()> {
    save_at(&location(), cookie)
}
fn save_at(path: &Path, cookie: &str) -> io::Result<()> {
    let cipher = protect(cookie.as_bytes(), ENTROPY)?;
    std::fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("Invalid session path"))?,
    )?;
    let temp = path.with_extension("session.pending");
    std::fs::write(&temp, cipher)?;
    std::fs::rename(temp, path)
}
pub fn load() -> Option<String> {
    load_at(&location())
}
fn load_at(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > 65536 {
        return None;
    }
    unprotect(&std::fs::read(path).ok()?, ENTROPY)
}
pub fn clear() -> io::Result<()> {
    match std::fs::remove_file(location()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
#[cfg(windows)]
mod dpapi {
    use std::os::raw::c_void;

    #[repr(C)]
    pub struct DataBlob {
        pub cb_data: u32,
        pub pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        #[link_name = "CryptProtectData"]
        pub fn protect(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        #[link_name = "CryptUnprotectData"]
        pub fn unprotect(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        #[link_name = "LocalFree"]
        pub fn local_free(h_mem: *mut c_void) -> *mut c_void;
    }

    /// 仅当前用户可解、禁止弹 UI。
    pub const FLAGS: u32 = 0x01; // CRYPTPROTECT_UI_FORBIDDEN
}

/// 加密明文字节串为 DPAPI 密文（Windows）。
#[cfg(windows)]
fn protect(plain: &[u8], entropy_key: &[u8]) -> io::Result<Vec<u8>> {
    use dpapi::{local_free, protect as dpapi_protect, DataBlob};

    let mut entropy = entropy_key.to_vec();
    let entropy_blob = DataBlob {
        cb_data: entropy.len() as u32,
        pb_data: entropy.as_mut_ptr(),
    };
    let mut input = plain.to_vec();
    let input_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };

    // SAFETY: 三个 DataBlob 都指向存活于本函数栈上的缓冲区；调用期间不被改动。
    let ok = unsafe {
        dpapi_protect(
            &input_blob,
            std::ptr::null(),
            &entropy_blob,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dpapi::FLAGS,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if out.pb_data.is_null() {
        return Err(io::Error::other("DPAPI returned no data"));
    }

    // SAFETY: out.pb_data 由 DPAPI 分配，须由 LocalFree 释放；先拷贝再释放。
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out.pb_data, out.cb_data as usize);
        let v = slice.to_vec();
        local_free(out.pb_data as *mut std::os::raw::c_void);
        v
    };
    Ok(result)
}

/// 解密 DPAPI 密文为明文字符串；失败返回 `None`（静默回匿名）。
#[cfg(windows)]
fn unprotect(cipher: &[u8], entropy_key: &[u8]) -> Option<String> {
    use dpapi::{local_free, unprotect as dpapi_unprotect, DataBlob};

    let mut entropy = entropy_key.to_vec();
    let entropy_blob = DataBlob {
        cb_data: entropy.len() as u32,
        pb_data: entropy.as_mut_ptr(),
    };
    let mut input = cipher.to_vec();
    let input_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let mut descr: *mut u16 = std::ptr::null_mut();

    // SAFETY: 同 protect；descr 由系统分配，须 LocalFree 释放。
    let ok = unsafe {
        dpapi_unprotect(
            &input_blob,
            &mut descr,
            &entropy_blob,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dpapi::FLAGS,
            &mut out,
        )
    };
    if ok == 0 || out.pb_data.is_null() {
        return None;
    }
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out.pb_data, out.cb_data as usize);
        let s = String::from_utf8_lossy(slice).to_string();
        local_free(out.pb_data as *mut std::os::raw::c_void);
        if !descr.is_null() {
            local_free(descr as *mut std::os::raw::c_void);
        }
        s
    };
    Some(result)
}

#[cfg(not(windows))]
fn protect(_plain: &[u8], _entropy_key: &[u8]) -> io::Result<Vec<u8>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "session persistence is Windows-only",
    ))
}

#[cfg(not(windows))]
fn unprotect(_cipher: &[u8], _entropy_key: &[u8]) -> Option<String> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn encrypted_session_survives_reopen_and_rejects_corruption() {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("data/test-session-{}.bin", std::process::id()));
        let sample = "MUSIC_U=qa-placeholder; __csrf=qa-only";
        save_at(&p, sample).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert!(!bytes.windows(sample.len()).any(|s| s == sample.as_bytes()));
        assert_eq!(load_at(&p).as_deref(), Some(sample));
        save_at(&p, sample).unwrap();
        std::fs::write(&p, b"corrupt").unwrap();
        assert!(load_at(&p).is_none());
        std::fs::remove_file(p).unwrap();
    }
}
