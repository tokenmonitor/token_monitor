//! The vault's Keychain item, read and written through the Security framework.
//!
//! The item is the one the Swift app keeps (service [`VAULT_SERVICE`], account
//! [`VAULT_ACCOUNT`]): a generic password whose data is the vault JSON. Both
//! apps read and write the same item, so an upgrade keeps every sign-in. The
//! calls and attributes are those of the Swift app's `SecItemKeychainBackend`.
#![allow(unsafe_code)]

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
use security_framework_sys::access_control::kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
use security_framework_sys::item::{
    kSecAttrAccount, kSecAttrLabel, kSecAttrService, kSecClass, kSecClassGenericPassword,
    kSecMatchLimit, kSecReturnData, kSecValueData,
};
use security_framework_sys::keychain_item::{SecItemAdd, SecItemCopyMatching, SecItemUpdate};
use tokenmon_platform::secrets::{VaultStore, VaultStoreError};
use zeroize::Zeroizing;

use crate::keychain::{ITEM_NOT_FOUND, VAULT_ACCOUNT, VAULT_LABEL, VAULT_SERVICE, describe_status};

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecAttrAccessible: CFStringRef;
    static kSecMatchLimitOne: CFStringRef;
}

/// The vault payload in the login Keychain.
pub struct KeychainVaultStore {
    service: String,
    account: String,
}

impl KeychainVaultStore {
    /// The item the Swift app uses.
    pub fn shared_item() -> Self {
        Self::new(VAULT_SERVICE, VAULT_ACCOUNT)
    }

    /// An item with the given service and account (tests use their own).
    pub fn new(service: &str, account: &str) -> Self {
        Self {
            service: service.to_owned(),
            account: account.to_owned(),
        }
    }

    fn key(raw: CFStringRef) -> CFString {
        // SAFETY: `raw` is one of the Security framework's static constants,
        // valid for the life of the process.
        unsafe { CFString::wrap_under_get_rule(raw) }
    }

    fn base_query(&self) -> Vec<(CFString, CFType)> {
        // SAFETY: reading the framework's static constants.
        unsafe {
            vec![
                (
                    Self::key(kSecClass),
                    Self::key(kSecClassGenericPassword).into_CFType(),
                ),
                (
                    Self::key(kSecAttrService),
                    CFString::new(&self.service).into_CFType(),
                ),
                (
                    Self::key(kSecAttrAccount),
                    CFString::new(&self.account).into_CFType(),
                ),
            ]
        }
    }

    fn update(&self, plain: &[u8]) -> i32 {
        let query = CFDictionary::from_CFType_pairs(&self.base_query());
        // SAFETY: reading a framework constant.
        let data_key = unsafe { Self::key(kSecValueData) };
        let change = CFDictionary::from_CFType_pairs(&[(
            data_key,
            CFData::from_buffer(plain).into_CFType(),
        )]);
        // SAFETY: both dictionaries are valid CF objects for the call.
        unsafe { SecItemUpdate(query.as_concrete_TypeRef(), change.as_concrete_TypeRef()) }
    }

    fn add(&self, plain: &[u8]) -> i32 {
        let mut pairs = self.base_query();
        // SAFETY: reading framework constants.
        unsafe {
            pairs.push((
                Self::key(kSecValueData),
                CFData::from_buffer(plain).into_CFType(),
            ));
            pairs.push((
                Self::key(kSecAttrAccessible),
                Self::key(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly).into_CFType(),
            ));
            pairs.push((
                Self::key(kSecAttrLabel),
                CFString::new(VAULT_LABEL).into_CFType(),
            ));
        }
        let attributes = CFDictionary::from_CFType_pairs(&pairs);
        let mut result = std::ptr::null();
        // SAFETY: a valid dictionary and an out pointer the call may leave null.
        let status = unsafe { SecItemAdd(attributes.as_concrete_TypeRef(), &raw mut result) };
        if !result.is_null() {
            // SAFETY: a returned object is owned by the caller.
            drop(unsafe { CFType::wrap_under_create_rule(result) });
        }
        status
    }
}

impl VaultStore for KeychainVaultStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        let mut pairs = self.base_query();
        // SAFETY: reading framework constants.
        unsafe {
            pairs.push((
                Self::key(kSecReturnData),
                CFBoolean::true_value().into_CFType(),
            ));
            pairs.push((
                Self::key(kSecMatchLimit),
                Self::key(kSecMatchLimitOne).into_CFType(),
            ));
        }
        let query = CFDictionary::from_CFType_pairs(&pairs);
        let mut result = std::ptr::null();
        // SAFETY: a valid query and an out pointer for the returned data.
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &raw mut result) };
        if status == ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(VaultStoreError(describe_status(status)));
        }
        if result.is_null() {
            return Err(VaultStoreError("the Keychain returned no data".into()));
        }
        // SAFETY: with kSecReturnData and one match the result is a CFData the
        // caller owns.
        let data = unsafe { CFType::wrap_under_create_rule(result) };
        let data = data
            .downcast_into::<CFData>()
            .ok_or_else(|| VaultStoreError("the Keychain item is not data".into()))?;
        Ok(Some(Zeroizing::new(data.bytes().to_vec())))
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        let status = match self.update(plain) {
            ITEM_NOT_FOUND => self.add(plain),
            status => status,
        };
        if status == 0 {
            Ok(())
        } else {
            Err(VaultStoreError(describe_status(status)))
        }
    }

    fn location(&self) -> String {
        format!("Keychain item {} / {}", self.service, self.account)
    }

    /// `SecItemUpdate` and `SecItemAdd` replace the data atomically, and a
    /// read-back would be one more access that can prompt for the password.
    fn confirms_saves(&self) -> bool {
        true
    }
}
