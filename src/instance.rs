use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
};

pub fn acquire() -> io::Result<Option<OwnedHandle>> {
    claim("Local\\DragonRustDesktopPet-v1")
}

fn claim(name: &str) -> io::Result<Option<OwnedHandle>> {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let already_exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let guard = OwnedHandle::from_raw_handle(handle);
        Ok(if already_exists { None } else { Some(guard) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_instance_is_ignored_until_the_original_handle_closes() {
        let name = format!("Local\\DragonRustTest-{}", std::process::id());
        let original = claim(&name).unwrap().expect("First instance");
        for _ in 0..3 {
            assert!(claim(&name).unwrap().is_none());
        }
        drop(original);
        assert!(
            claim(&name).unwrap().is_some(),
            "Exit must permit restarting"
        );
    }

    #[test]
    fn unrelated_instances_do_not_share_the_test_lock() {
        let name = format!("Local\\DragonRustOtherTest-{}", std::process::id());
        let _other = claim(&name).unwrap().unwrap();
        let _pet = claim(&format!("{name}-pet")).unwrap().unwrap();
        assert!(claim(&name).unwrap().is_none());
    }
}
