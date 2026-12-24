use core::ffi::c_void;
use core::ptr::null_mut;

use crate::win32::{to_wide_null, LPCWSTR};

type HKEY = *mut c_void;

const HKEY_CURRENT_USER: HKEY = 0x8000_0001_u32 as i32 as isize as HKEY;
const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const RRF_RT_REG_BINARY: u32 = 0x0000_0008;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        hkey: HKEY,
        sub_key: LPCWSTR,
        value: LPCWSTR,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        data_len: *mut u32,
    ) -> u32;
    fn RegSetKeyValueW(
        hkey: HKEY,
        sub_key: LPCWSTR,
        value: LPCWSTR,
        kind: u32,
        data: *const c_void,
        data_len: u32,
    ) -> u32;
    fn RegDeleteKeyValueW(hkey: HKEY, sub_key: LPCWSTR, value: LPCWSTR) -> u32;
    #[cfg(test)]
    fn RegDeleteTreeW(hkey: HKEY, sub_key: LPCWSTR) -> u32;
}

pub fn read_string(sub_key: &str, name: &str) -> Option<String> {
    let bytes = read_bytes(sub_key, name, RRF_RT_REG_SZ)?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

pub fn read_binary(sub_key: &str, name: &str) -> Option<Vec<u8>> {
    read_bytes(sub_key, name, RRF_RT_REG_BINARY)
}

pub fn read_dword(sub_key: &str, name: &str) -> Option<u32> {
    let bytes = read_bytes(sub_key, name, RRF_RT_REG_DWORD)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

pub fn write_string(sub_key: &str, name: &str, text: &str) -> bool {
    let sub_key = to_wide_null(sub_key);
    let name = to_wide_null(name);
    let data = to_wide_null(text);
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    status == ERROR_SUCCESS
}

pub fn delete_value(sub_key: &str, name: &str) -> bool {
    let sub_key = to_wide_null(sub_key);
    let name = to_wide_null(name);
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, sub_key.as_ptr(), name.as_ptr()) };
    status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND
}

fn read_bytes(sub_key: &str, name: &str, flags: u32) -> Option<Vec<u8>> {
    let sub_key = to_wide_null(sub_key);
    let name = to_wide_null(name);
    let mut len: u32 = 0;
    let query = |data: *mut c_void, len: &mut u32| unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            name.as_ptr(),
            flags,
            null_mut(),
            data,
            len,
        )
    };

    if query(null_mut(), &mut len) != ERROR_SUCCESS {
        return None;
    }
    let mut data = vec![0u8; len as usize];
    if query(data.as_mut_ptr().cast(), &mut len) != ERROR_SUCCESS {
        return None;
    }
    data.truncate(len as usize);
    Some(data)
}

#[cfg(test)]
pub mod test_support {
    use super::*;

    const REG_BINARY: u32 = 3;

    pub fn write_binary(sub_key: &str, name: &str, data: &[u8]) -> bool {
        let sub_key = to_wide_null(sub_key);
        let name = to_wide_null(name);
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                sub_key.as_ptr(),
                name.as_ptr(),
                REG_BINARY,
                data.as_ptr().cast(),
                data.len() as u32,
            )
        };
        status == ERROR_SUCCESS
    }

    pub fn delete_tree(sub_key: &str) {
        let sub_key = to_wide_null(sub_key);
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, sub_key.as_ptr());
        }
    }
}
