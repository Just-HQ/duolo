//! Reading and writing the Windows registry: WSL's keys (`wsl`), and the PATH the user's programs see
//! (`agent_path`).

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_READ, KEY_SET_VALUE,
    REG_EXPAND_SZ, RRF_NOEXPAND, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub(crate) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by `open` and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    pub(crate) fn open(root: HKEY, path: &str) -> Option<Self> {
        Self::open_with(root, path, KEY_READ)
    }

    /// Opened to read and change its values.
    pub(crate) fn open_writable(root: HKEY, path: &str) -> Option<Self> {
        Self::open_with(root, path, KEY_READ | KEY_SET_VALUE)
    }

    pub(crate) fn child(&self, path: &str) -> Option<Self> {
        Self::open(self.0, path)
    }

    fn open_with(root: HKEY, path: &str, access: u32) -> Option<Self> {
        let mut key: HKEY = null_mut();
        // SAFETY: the path is NUL-terminated and outlives the call; `key` is written only on success.
        let found = unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, access, &mut key) };
        (found == ERROR_SUCCESS).then_some(Self(key))
    }

    /// A text value; `%VARIABLES%` in an expandable one are replaced by their values.
    pub(crate) fn string(&self, value: &str) -> Option<String> {
        self.text(value, RRF_RT_REG_SZ)
    }

    /// A text value as it is written, `%VARIABLES%` and all.
    pub(crate) fn string_raw(&self, value: &str) -> Option<String> {
        self.text(value, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND)
    }

    fn text(&self, value: &str, flags: u32) -> Option<String> {
        let value = wide(value);
        let mut bytes = 0u32;
        // SAFETY: a size query, no buffer.
        let sized = unsafe { RegGetValueW(self.0, null(), value.as_ptr(), flags, null_mut(), null_mut(), &mut bytes) };
        if sized != ERROR_SUCCESS {
            return None;
        }
        let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
        // SAFETY: `text` holds `bytes` bytes.
        let read = unsafe {
            RegGetValueW(self.0, null(), value.as_ptr(), flags, null_mut(), text.as_mut_ptr().cast(), &mut bytes)
        };
        if read != ERROR_SUCCESS {
            return None;
        }
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..end]))
    }

    /// Writes an expandable text value (as Windows keeps `Path`).
    pub(crate) fn set_expandable(&self, value: &str, text: &str) -> bool {
        let data = wide(text);
        // SAFETY: `data` is NUL-terminated and its byte length is passed.
        let written = unsafe {
            RegSetValueExW(
                self.0,
                wide(value).as_ptr(),
                0,
                REG_EXPAND_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        written == ERROR_SUCCESS
    }

    pub(crate) fn dword(&self, value: &str) -> Option<u32> {
        let value = wide(value);
        let (mut number, mut bytes) = (0u32, 4u32);
        // SAFETY: `number` holds the 4 bytes of a DWORD.
        let read = unsafe {
            RegGetValueW(
                self.0,
                null(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut number as *mut u32).cast(),
                &mut bytes,
            )
        };
        (read == ERROR_SUCCESS).then_some(number)
    }

    pub(crate) fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0.. {
            // Key names are at most 255 characters.
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: `name` holds `len` characters; the other outputs aren't asked for.
            let found = unsafe {
                RegEnumKeyExW(self.0, index, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
            };
            if found != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        names
    }
}
