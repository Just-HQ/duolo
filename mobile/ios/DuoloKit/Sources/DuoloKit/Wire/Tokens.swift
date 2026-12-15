import Foundation

/// Tokens by kind (crates/duolo-core/src/tokens.rs `Tokens`): `input` is what wasn't read from the cache.
public struct Tokens: Codable, Hashable, Sendable {
    public var input: Int64
    public var cacheRead: Int64
    public var cacheWrite: Int64
    public var output: Int64

    public init(input: Int64 = 0, cacheRead: Int64 = 0, cacheWrite: Int64 = 0, output: Int64 = 0) {
        self.input = input
        self.cacheRead = cacheRead
        self.cacheWrite = cacheWrite
        self.output = output
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        input = try c.value(.input, or: 0)
        cacheRead = try c.value(.cacheRead, or: 0)
        cacheWrite = try c.value(.cacheWrite, or: 0)
        output = try c.value(.output, or: 0)
    }

    public var total: Int64 { input + cacheRead + cacheWrite + output }
}

/// The tokens a computer's agents used in a period (`TokenReport`), as the token tab shows it.
public struct TokenReport: Codable, Hashable, Sendable {
    /// When the computer put it together (Unix milliseconds).
    public var at: Int64
    public var days: Int
    /// The buckets are hours (the last 24), not days.
    public var hourly: Bool
    public var total: Tokens
    public var sessions: Int
    /// The most first.
    public var agents: [AgentTokens]
    /// The most first.
    public var models: [ModelTokens]
    /// Oldest first, each with every agent's total in `agents`' order.
    public var buckets: [TokenBucket]
    /// The request it answers (`PhoneMessage.tokenUsage`'s).
    public var request: String?

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        at = try c.value(.at, or: 0)
        days = try c.value(.days, or: 0)
        hourly = try c.value(.hourly, or: false)
        total = try c.value(.total, or: Tokens())
        sessions = try c.value(.sessions, or: 0)
        agents = try c.value(.agents, or: [])
        models = try c.value(.models, or: [])
        buckets = try c.value(.buckets, or: [])
        request = try c.decodeIfPresent(String.self, forKey: .request)
    }
}

public struct AgentTokens: Codable, Hashable, Sendable {
    public var agent: String
    public var name: String
    /// Its brand color (`#d97757`), when its plugin says.
    public var color: String?
    public var tokens: Tokens
    public var sessions: Int

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        agent = try c.decode(String.self, forKey: .agent)
        name = try c.value(.name, or: agent)
        color = try c.decodeIfPresent(String.self, forKey: .color)
        tokens = try c.value(.tokens, or: Tokens())
        sessions = try c.value(.sessions, or: 0)
    }
}

public struct ModelTokens: Codable, Hashable, Sendable {
    public var model: String
    public var agent: String
    public var tokens: Tokens
}

public struct TokenBucket: Codable, Hashable, Sendable {
    /// Its start (Unix seconds).
    public var start: Int64
    public var agents: [Int64]
}
