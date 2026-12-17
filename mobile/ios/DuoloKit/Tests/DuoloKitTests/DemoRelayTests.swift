import Foundation
import Testing

@testable import DuoloKit

private final class DemoProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let demo = try! Repo.json("mobile/contract/behavior.json")["demoRelay"]
        let token = demo["tokenPrefix"].string + "test"
        let valid = request.httpMethod == "POST" && request.url?.path == demo["path"].string
            && request.value(forHTTPHeaderField: "Authorization") == "Bearer " + token
        var data = request.httpBody ?? Data()
        if let stream = request.httpBodyStream {
            stream.open()
            defer { stream.close() }
            var bytes = [UInt8](repeating: 0, count: 128)
            let count = stream.read(&bytes, maxLength: bytes.count)
            if count > 0 { data.append(contentsOf: bytes.prefix(count)) }
        }
        let first = (try? JSONDecoder().decode(JSONValue.self, from: data)) == demo["open"]
        let status = valid ? (first ? 200 : 401) : 400
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(#"["hello","next"]"#.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

@Test func usesAuthenticatedPostsForDemoFrames() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [DemoProtocol.self]
    let transport = URLSessionTransport(session: URLSession(configuration: config))
    let connection = try await transport.open(server: URL(string: "https://example.org/demo")!, token: "demo_http_test")
    defer { connection.close() }
    #expect(try await connection.receive() == "hello")
    #expect(try await connection.receive() == "next")
    try await connection.send(#"{"type":"ping"}"#)
    do {
        _ = try await connection.receive()
        Issue.record("An expired demo must close")
    } catch let closed as RelayClosed {
        #expect(closed.code == 4401)
    }
}
