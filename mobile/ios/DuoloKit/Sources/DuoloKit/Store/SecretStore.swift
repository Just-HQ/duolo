import Foundation
import Security

/// 一台电脑的机密：登录令牌、这台手机的私钥、配对时的一次性密码。
public struct Secrets: Codable, Hashable, Sendable {
    public let token: String
    public let privateKey: Data
    public let secret: Data

    public init(token: String, privateKey: Data, secret: Data) {
        self.token = token
        self.privateKey = privateKey
        self.secret = secret
    }
}

public protocol SecretStore: Sendable {
    func load(_ computer: String) throws -> Secrets?
    func save(_ secrets: Secrets, for computer: String) throws
    func remove(_ computer: String) throws
}

/// 钥匙串。只在这台手机上，不随备份和 iCloud 走；解锁过一次之后后台也能用。
public struct Keychain: SecretStore {
    public struct Failure: Error { public let status: OSStatus }

    private let service: String

    public init(service: String = "io.duolo.app.pairing") {
        self.service = service
    }

    private func query(_ name: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: name]
    }

    public func load(_ computer: String) throws -> Secrets? { try value(computer) }

    public func save(_ secrets: Secrets, for computer: String) throws { try put(secrets, computer) }

    public func remove(_ computer: String) throws { try delete(computer) }

    func value<T: Decodable>(_ name: String) throws -> T? {
        var q = query(name)
        q[kSecReturnData] = true
        var out: CFTypeRef?
        switch SecItemCopyMatching(q as CFDictionary, &out) {
        case errSecSuccess: return try (out as? Data).map { try JSONDecoder().decode(T.self, from: $0) }
        case errSecItemNotFound: return nil
        case let status: throw Failure(status: status)
        }
    }

    func put<T: Encodable>(_ value: T, _ name: String) throws {
        let data = try JSONEncoder().encode(value)
        let attributes: [CFString: Any] = [
            kSecValueData: data, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        var status = SecItemUpdate(query(name) as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(query(name).merging(attributes) { $1 } as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw Failure(status: status) }
    }

    func delete(_ name: String) throws {
        let status = SecItemDelete(query(name) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure(status: status) }
    }
}

/// Where the phone keeps its accounts, one a server.
public protocol AccountStore: Sendable {
    func load(server: URL) throws -> Account?
    func save(_ account: Account) throws
    func remove(server: URL) throws
}

/// Accounts in the keychain, as computers' secrets are.
public struct AccountKeychain: AccountStore {
    private let keychain = Keychain(service: "io.duolo.app.account")

    public init() {}

    public func load(server: URL) throws -> Account? { try keychain.value(server.absoluteString) }
    public func save(_ account: Account) throws { try keychain.put(account, account.server.absoluteString) }
    public func remove(server: URL) throws { try keychain.delete(server.absoluteString) }
}
