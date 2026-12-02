//! [`LoginItemService`] over `SMAppService.mainApp` (macOS 13 and later).
#![allow(unsafe_code)]

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::NSError;
use tokenmon_platform::shell::{LoginItemService, LoginItemStatus, ShellError};

use crate::login_item::status_from_raw;

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// Registers this app bundle to open at login.
pub struct MainAppLoginItem;

impl MainAppLoginItem {
    fn service() -> Result<Retained<AnyObject>, ShellError> {
        let class = AnyClass::get(c"SMAppService")
            .ok_or_else(|| ShellError::LoginItem("SMAppService is unavailable".into()))?;
        // SAFETY: `+[SMAppService mainAppService]` takes no arguments and
        // returns an autoreleased SMAppService.
        let service: Option<Retained<AnyObject>> = unsafe { msg_send![class, mainAppService] };
        service.ok_or_else(|| ShellError::LoginItem("no main app service".into()))
    }

    fn call(selector_register: bool) -> Result<(), ShellError> {
        let service = Self::service()?;
        let mut error: *mut NSError = std::ptr::null_mut();
        // SAFETY: both selectors take an `NSError **` out parameter and return BOOL.
        let ok: Bool = unsafe {
            if selector_register {
                msg_send![&*service, registerAndReturnError: &raw mut error]
            } else {
                msg_send![&*service, unregisterAndReturnError: &raw mut error]
            }
        };
        if ok.as_bool() {
            return Ok(());
        }
        // SAFETY: on failure the out parameter holds an autoreleased NSError or nil.
        let message = unsafe { error.as_ref() }.map_or_else(
            || "unknown error".to_owned(),
            |e| e.localizedDescription().to_string(),
        );
        Err(ShellError::LoginItem(message))
    }
}

impl LoginItemService for MainAppLoginItem {
    fn register(&self) -> Result<(), ShellError> {
        Self::call(true)
    }

    fn unregister(&self) -> Result<(), ShellError> {
        if self.status()? == LoginItemStatus::NotRegistered {
            return Ok(());
        }
        Self::call(false)
    }

    fn status(&self) -> Result<LoginItemStatus, ShellError> {
        let service = Self::service()?;
        // SAFETY: `status` is an NSInteger property.
        let raw: isize = unsafe { msg_send![&*service, status] };
        Ok(status_from_raw(raw))
    }
}
