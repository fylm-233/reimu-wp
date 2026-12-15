use std::ffi::{c_char, CStr, CString};
/// # Safety
/// input must point to a live NUL-terminated UTF-8 buffer for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn reimu_mobile_request(input: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if input.is_null() {
            return Err("Null request".to_string());
        }
        let text = unsafe { CStr::from_ptr(input) }
            .to_str()
            .map_err(|_| "Invalid UTF-8".to_string())?;
        reimu_mobile_core::dispatch(text)
    });
    let output = match result {
        Ok(Ok(data)) => serde_json::json!({"ok":true,"data":data}),
        Ok(Err(e)) => serde_json::json!({"ok":false,"error":e}),
        Err(_) => serde_json::json!({"ok":false,"error":"Core panic contained"}),
    };
    CString::new(output.to_string())
        .expect("JSON escapes NUL")
        .into_raw()
}
/// # Safety
/// ptr must be null or a still-owned result of reimu_mobile_request; free exactly once.
#[no_mangle]
pub unsafe extern "C" fn reimu_mobile_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ffi_ownership_and_error_envelope() {
        unsafe {
            let input = CString::new(r#"{"operation":"capabilities"}"#).unwrap();
            let p = reimu_mobile_request(input.as_ptr());
            let json: serde_json::Value =
                serde_json::from_slice(CStr::from_ptr(p).to_bytes()).unwrap();
            assert_eq!(json["ok"], true);
            reimu_mobile_free(p);
            let p = reimu_mobile_request(std::ptr::null());
            assert!(CStr::from_ptr(p).to_string_lossy().contains("false"));
            reimu_mobile_free(p);
        }
    }
}
