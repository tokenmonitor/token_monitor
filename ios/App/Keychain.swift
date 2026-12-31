import Foundation
import Security

/// The one Keychain item holding the sessions: this iPhone only, readable after
/// the first unlock and never synced. It stays in the app's own access group,
/// so the widget cannot read it.
final class Keychain: SecretStorage {
    private var query: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: "com.modelmonitor.app.ios.vault",
            kSecAttrAccount: "vault",
        ]
    }

    func load() throws -> Data? {
        var request = query
        request[kSecReturnData] = true
        request[kSecMatchLimit] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &item)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess, let data = item as? Data else {
            throw StorageError.Refused(status: status)
        }
        return data
    }

    func save(data: Data) throws {
        let change = [kSecValueData: data] as CFDictionary
        var status = SecItemUpdate(query as CFDictionary, change)
        if status == errSecItemNotFound {
            var item = query
            item[kSecValueData] = data
            item[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else {
            throw StorageError.Refused(status: status)
        }
    }
}
