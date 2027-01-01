use super::Secret;
use std::{ffi::c_void, ptr};

type ItemRef = *mut c_void;
const SERVICE: &[u8] = b"com.aetherflow.standalone.cloud";
const ACCOUNT: &[u8] = b"openai";
const NOT_FOUND: i32 = -25300;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainFindGenericPassword(
        keychain: *const c_void,
        service_len: u32,
        service: *const u8,
        account_len: u32,
        account: *const u8,
        value_len: *mut u32,
        value: *mut *mut c_void,
        item: *mut ItemRef,
    ) -> i32;
    fn SecKeychainAddGenericPassword(
        keychain: *const c_void,
        service_len: u32,
        service: *const u8,
        account_len: u32,
        account: *const u8,
        value_len: u32,
        value: *const c_void,
        item: *mut ItemRef,
    ) -> i32;
    fn SecKeychainItemModifyAttributesAndData(
        item: ItemRef,
        attr_list: *const c_void,
        value_len: u32,
        value: *const c_void,
    ) -> i32;
    fn SecKeychainItemDelete(item: ItemRef) -> i32;
    fn SecKeychainItemFreeContent(attr_list: *mut c_void, value: *mut c_void) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(item: *const c_void);
}

struct Item(ItemRef);
impl Drop for Item {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn lookup_item() -> Result<Option<Item>, String> {
    let mut item = Item(ptr::null_mut());
    let status = unsafe {
        SecKeychainFindGenericPassword(
            ptr::null(),
            SERVICE.len() as u32,
            SERVICE.as_ptr(),
            ACCOUNT.len() as u32,
            ACCOUNT.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut item.0,
        )
    };
    match status {
        0 if !item.0.is_null() => Ok(Some(item)),
        NOT_FOUND => Ok(None),
        _ => Err("Could not access the Creative Assistant item in Keychain.".into()),
    }
}

pub(super) fn save(key: &Secret) -> Result<(), String> {
    let status = match lookup_item()? {
        Some(item) => unsafe {
            SecKeychainItemModifyAttributesAndData(
                item.0,
                ptr::null(),
                key.0.len() as u32,
                key.0.as_ptr().cast(),
            )
        },
        None => unsafe {
            SecKeychainAddGenericPassword(
                ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                ACCOUNT.len() as u32,
                ACCOUNT.as_ptr(),
                key.0.len() as u32,
                key.0.as_ptr().cast(),
                ptr::null_mut(),
            )
        },
    };
    if status == 0 {
        Ok(())
    } else {
        Err("Could not save the API key in Keychain.".into())
    }
}

pub(super) fn remove() -> Result<(), String> {
    if let Some(item) = lookup_item()? {
        if unsafe { SecKeychainItemDelete(item.0) } != 0 {
            return Err("Could not remove the API key from Keychain.".into());
        }
    }
    Ok(())
}

pub(super) fn load() -> Result<Secret, String> {
    let mut length = 0;
    let mut bytes = ptr::null_mut();
    let status = unsafe {
        SecKeychainFindGenericPassword(
            ptr::null(),
            SERVICE.len() as u32,
            SERVICE.as_ptr(),
            ACCOUNT.len() as u32,
            ACCOUNT.as_ptr(),
            &mut length,
            &mut bytes,
            ptr::null_mut(),
        )
    };
    let result = match status {
        0 if !bytes.is_null() && (8..=512).contains(&length) => {
            Secret::parse(unsafe { std::slice::from_raw_parts(bytes.cast(), length as usize) })
        }
        NOT_FOUND => Err("Save an OpenAI API key in Keychain before sending.".into()),
        _ => Err("Keychain did not return a usable OpenAI API key.".into()),
    };
    if !bytes.is_null() {
        unsafe { SecKeychainItemFreeContent(ptr::null_mut(), bytes) };
    }
    result
}
