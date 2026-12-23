use std::{
    ffi::c_void,
    fs, io,
    path::{Path, PathBuf},
    ptr, slice,
};

#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(address: *mut c_void) -> *mut c_void;
}

fn protect(input: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    let blob = Blob {
        len: u32::try_from(input.len()).map_err(io::Error::other)?,
        data: input.as_ptr().cast_mut(),
    };
    let mut output = Blob {
        len: 0,
        data: ptr::null_mut(),
    };
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &blob,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                1,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &blob,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                1,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = slice::from_raw_parts(output.data, output.len as usize).to_vec();
        LocalFree(output.data.cast());
        Ok(result)
    }
}
fn path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("mcp-{id}.dpapi"))
}
pub fn create(dir: &Path, id: &str) -> crate::Result<()> {
    let p = path(dir, id);
    if p.exists() {
        load(dir, id)?;
        return Ok(());
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    crate::atomic(&p, &protect(&bytes, true)?)
}
pub fn load(dir: &Path, id: &str) -> crate::Result<String> {
    let bytes = protect(&fs::read(path(dir, id))?, false)?;
    if bytes.len() != 32 {
        return Err("invalid local Gateway credential".into());
    }
    Ok(hex::encode(bytes))
}
