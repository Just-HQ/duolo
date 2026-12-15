import Foundation
import Testing

@testable import DuoloKit

/// mobile/contract/signin.json: the same samples as Android.
@Suite struct SignInContract {
    let contract = try! Repo.json("mobile/contract/signin.json")

    @Test func challengeOfAVerifier() {
        for c in contract["challenge"].array {
            #expect(BrowserSignIn.challenge(c["verifier"].string) == c["challenge"].string)
        }
    }

    @Test func verifiersAreFreshAndLongEnough() {
        let a = BrowserSignIn.verifier()
        #expect(a.count == contract["verifier"]["length"].int.map(Int.init))
        #expect(a.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" })
        #expect(a != BrowserSignIn.verifier())
    }

    @Test func whereTheBrowserStarts() {
        for c in contract["start"].array {
            let server = try! #require(PairingLink.serverURL(c["server"].string))
            let url = BrowserSignIn.start(server: server, provider: c["provider"].string, challenge: c["challenge"].string)
            #expect(url.absoluteString == c["url"].string)
        }
    }

    @Test func theLinkBack() {
        for c in contract["callback"].array {
            let got = URL(string: c["link"].string).flatMap(BrowserSignIn.callback)
            if c["ours"] == .bool(false) {
                #expect(got == nil, "\(c["why"].string)")
            } else if case .string(let error) = c["error"] {
                #expect(got == .failed(error), "\(c["why"].string)")
            } else {
                #expect(got == .signedIn(flow: c["flow"].string))
            }
        }
    }
}
