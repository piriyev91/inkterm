//! The Keychain items (FR-HOST-8). An item is open only to the program that made it, known by its
//! code hash, so this helper both writes and reads them.
//!
//! The file-based Keychain calls are deprecated, but the newer ones need an entitlement that only a
//! signature with an Apple team can have.

use std::ffi::c_void;
use std::ptr;

use crate::item::Item;
use crate::secret::{Secret, wipe};

type OsStatus = i32;
type Keychain = *const c_void;
type ItemRef = *const c_void;

const NOT_FOUND: OsStatus = -25300;
/// The service of every item; the account is the item's id.
const SERVICE: &str = "dev.inkterm.Inkterm.login";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainFindGenericPassword(
        keychain: Keychain,
        service_len: u32,
        service: *const u8,
        account_len: u32,
        account: *const u8,
        data_len: *mut u32,
        data: *mut *mut c_void,
        item: *mut ItemRef,
    ) -> OsStatus;
    fn SecKeychainAddGenericPassword(
        keychain: Keychain,
        service_len: u32,
        service: *const u8,
        account_len: u32,
        account: *const u8,
        data_len: u32,
        data: *const c_void,
        item: *mut ItemRef,
    ) -> OsStatus;
    fn SecKeychainItemFreeContent(attrs: *mut c_void, data: *mut c_void) -> OsStatus;
    fn SecKeychainItemDelete(item: ItemRef) -> OsStatus;
    #[cfg(feature = "test-keychain")]
    fn SecKeychainOpen(path: *const std::ffi::c_char, keychain: *mut Keychain) -> OsStatus;
    #[cfg(feature = "test-keychain")]
    fn SecKeychainSetUserInteractionAllowed(state: u8) -> OsStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Why the Keychain did not do it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// No item with this id.
    Missing,
    /// The item's content is not one of ours.
    Content,
    /// The system's status.
    Status(i32),
}

/// The login keychain (null = the default one).
#[cfg(not(feature = "test-keychain"))]
#[allow(clippy::unnecessary_wraps)] // The same signature as the one for the tests.
fn keychain() -> Result<Keychain, Error> {
    Ok(ptr::null())
}

/// Tests: the named keychain file, and never a question on the screen.
#[cfg(feature = "test-keychain")]
fn keychain() -> Result<Keychain, Error> {
    let path = std::env::var("INKTERM_ASKPASS_TEST_KEYCHAIN").map_err(|_| Error::Status(-1))?;
    let path = std::ffi::CString::new(path).map_err(|_| Error::Status(-1))?;
    let mut k: Keychain = ptr::null();
    // SAFETY: a valid C string and a valid place for the result.
    let s = unsafe {
        SecKeychainSetUserInteractionAllowed(0);
        SecKeychainOpen(path.as_ptr(), &raw mut k)
    };
    if s == 0 { Ok(k) } else { Err(Error::Status(s)) }
}

fn len(b: &[u8]) -> Result<u32, Error> {
    u32::try_from(b.len()).map_err(|_| Error::Content)
}

fn check(s: OsStatus) -> Result<(), Error> {
    match s {
        0 => Ok(()),
        NOT_FOUND => Err(Error::Missing),
        s => Err(Error::Status(s)),
    }
}

/// Reads the item `id`.
///
/// # Errors
/// See [`Error`].
pub fn read(id: &str) -> Result<Item, Error> {
    let (mut n, mut data) = (0_u32, ptr::null_mut::<c_void>());
    // SAFETY: pointer and length pairs of live slices; valid places for the results.
    check(unsafe {
        SecKeychainFindGenericPassword(
            keychain()?,
            len(SERVICE.as_bytes())?,
            SERVICE.as_ptr(),
            len(id.as_bytes())?,
            id.as_ptr(),
            &raw mut n,
            &raw mut data,
            ptr::null_mut(),
        )
    })?;
    if data.is_null() {
        return Err(Error::Content);
    }
    // SAFETY: the call succeeded: `data` points at `n` bytes that are ours until freed.
    let bytes = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), n as usize) };
    let copy = Secret::new(bytes.to_vec());
    wipe(bytes);
    // SAFETY: `data` came from the call above and is not used again.
    unsafe { SecKeychainItemFreeContent(ptr::null_mut(), data) };
    Item::parse(copy.bytes()).map_err(|_| Error::Content)
}

/// Deletes the item `id`.
///
/// # Errors
/// See [`Error`].
pub fn delete(id: &str) -> Result<(), Error> {
    let mut item: ItemRef = ptr::null();
    // SAFETY: as in `read`; no content is asked for.
    check(unsafe {
        SecKeychainFindGenericPassword(
            keychain()?,
            len(SERVICE.as_bytes())?,
            SERVICE.as_ptr(),
            len(id.as_bytes())?,
            id.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            &raw mut item,
        )
    })?;
    // SAFETY: the call succeeded and handed over one reference, released here once.
    let s = unsafe {
        let s = SecKeychainItemDelete(item);
        CFRelease(item);
        s
    };
    check(s)
}

/// Saves `item` under `id`. An item that is there is replaced, not changed: another program may
/// have made it, and it would stay open to that program.
///
/// # Errors
/// See [`Error`].
pub fn write(id: &str, item: &Item) -> Result<(), Error> {
    match delete(id) {
        Ok(()) | Err(Error::Missing) => {}
        Err(e) => return Err(e),
    }
    let payload = item.payload();
    let b = payload.bytes();
    // SAFETY: pointer and length pairs of live slices; the new item is not asked for.
    check(unsafe {
        SecKeychainAddGenericPassword(
            keychain()?,
            len(SERVICE.as_bytes())?,
            SERVICE.as_ptr(),
            len(id.as_bytes())?,
            id.as_ptr(),
            len(b)?,
            b.as_ptr().cast(),
            ptr::null_mut(),
        )
    })
}
