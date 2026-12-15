import CryptoKit
import Foundation

/// What a server asks of a phone before it pairs (`GET /v1/account/options`, docs/design/mobile-sign-in.md).
public struct SignInOptions: Codable, Hashable, Sendable {
    public let required: Bool
    /// `apple`, `google`, `github`, `email`, in the order to show them.
    public let methods: [String]

    public init(required: Bool, methods: [String]) {
        self.required = required
        self.methods = methods
    }

    /// A server from before accounts: phones pair without signing in.
    public static let none = SignInOptions(required: false, methods: [])
}

/// This phone signed in to a server. The token is the account's own session, apart from each computer's.
public struct Account: Codable, Hashable, Sendable {
    public let server: URL
    public let token: String
    public var email: String

    public init(server: URL, token: String, email: String) {
        self.server = server
        self.token = token
        self.email = email
    }
}

/// Signing in with Google or GitHub in the system browser. The phone opens `start` with the challenge of a verifier it
/// keeps; the browser comes back to `duolo://signed-in?flow=…`, and the phone takes its session with the verifier
/// (`ServerAPI.exchange`). Samples in mobile/contract/signin.json.
public enum BrowserSignIn {
    public enum Callback: Hashable, Sendable {
        case signedIn(flow: String)
        /// An error code (`error.<code>`).
        case failed(String)
    }

    private static let errors: Set<String> = ["signInFailed", "signInExpired"]

    /// 32 random bytes, base64url.
    public static func verifier() -> String {
        Data((0..<32).map { _ in UInt8.random(in: 0...255) }).base64URL
    }

    public static func challenge(_ verifier: String) -> String {
        Data(SHA256.hash(data: Data(verifier.utf8))).base64URL
    }

    public static func start(server: URL, provider: String, challenge: String) -> URL {
        server.appending(path: "/v1/account/native/start")
            .appending(queryItems: [URLQueryItem(name: "provider", value: provider), URLQueryItem(name: "challenge", value: challenge)])
    }

    /// What a link back into the app says; nil when it isn't one.
    public static func callback(_ url: URL) -> Callback? {
        guard url.scheme?.lowercased() == "duolo", url.host == "signed-in" else { return nil }
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func item(_ name: String) -> String? { items.first { $0.name == name }?.value }
        if let error = item("error") { return .failed(errors.contains(error) ? error : "signInFailed") }
        guard let flow = item("flow"), !flow.isEmpty else { return .failed("signInFailed") }
        return .signedIn(flow: flow)
    }
}

extension Data {
    var base64URL: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}
