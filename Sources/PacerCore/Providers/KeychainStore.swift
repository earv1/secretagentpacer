import Foundation
import Security

/// Native Keychain access for SecretAgentPacer's own items (works inside App Sandbox).
public enum KeychainStore {
    public static let defaultService = "com.earv1.SecretAgentPacer"

    public static func readSecret(account: String, service: String = defaultService) throws -> String {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        guard status == errSecSuccess, let data = item as? Data else {
            if status == errSecItemNotFound {
                throw ProviderError("Keychain item \"\(service)/\(account)\" not found")
            }
            throw ProviderError("Keychain read failed (OSStatus \(status))")
        }
        let secret = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !secret.isEmpty else {
            throw ProviderError("Keychain item \"\(service)/\(account)\" is empty")
        }
        return secret
    }

    public static func saveSecret(_ secret: String, account: String, service: String = defaultService) throws {
        let data = Data(secret.utf8)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        let attributes: [String: Any] = [
            kSecValueData as String: data,
        ]
        let updateStatus = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if updateStatus == errSecItemNotFound {
            var addQuery = query
            addQuery[kSecValueData as String] = data
            let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
            guard addStatus == errSecSuccess else {
                throw ProviderError("Keychain write failed (OSStatus \(addStatus))")
            }
        } else if updateStatus != errSecSuccess {
            throw ProviderError("Keychain update failed (OSStatus \(updateStatus))")
        }
    }
}

/// CLI-backed Keychain reader used only in the unsandboxed Direct build to read external CLI
/// Keychain items (e.g. Claude Code credentials).
public enum KeychainCLI {
    public static func readGenericPassword(service: String, account: String? = nil, timeout: TimeInterval = 10) throws -> String {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/security")
        p.arguments = ["find-generic-password", "-s", service] + (account.map { ["-a", $0] } ?? []) + ["-w"]
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        try p.run()
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { if p.isRunning { p.terminate() } }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        let status = p.terminationStatus
        if status == 44 {
            throw ProviderError("Keychain item \"\(service)\" not found")
        } else if status != 0 {
            throw ProviderError("Keychain read for \"\(service)\" failed (security exit \(status))")
        }
        var s = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        if !s.isEmpty, s.count % 2 == 0, s.allSatisfy({ $0.isHexDigit }) {
            if let hexData = hexDecode(s) {
                let decoded = String(decoding: hexData, as: UTF8.self)
                if decoded.hasPrefix("{") {
                    s = decoded
                }
            }
        }
        return s
    }

    private static func hexDecode(_ s: String) -> Data? {
        var data = Data(capacity: s.count / 2)
        let chars = Array(s)
        var i = 0
        while i < chars.count {
            guard let hi = chars[i].hexDigitValue, let lo = chars[i + 1].hexDigitValue else { return nil }
            data.append(UInt8(hi * 16 + lo))
            i += 2
        }
        return data
    }
}
