import Foundation
import Testing

@testable import DuoloKit

/// A form an agent asks in chat mode is filled in as on the desktop: the cases in the contract (`forms`).
@Suite struct FormTests {
    let contract = try! Repo.json("mobile/contract/behavior.json")["forms"]

    @Test func answersFitAsTheContractSays() throws {
        for c in contract["fits"].array {
            let question = try c["question"].decoded(FormQuestion.self)
            #expect(try c["answer"].decoded(FormAnswer.self).fits(question) == c["out"].bool, "\(c["name"].string)")
        }
    }

    @Test func editorKeepsIndentation() throws {
        let example = contract["fits"].array.first { $0["question"]["textInput"]["multiline"].bool == true }!
        let q = try example["question"].decoded(FormQuestion.self)
        let answer = FormAnswer(text: q.textInput!.prefill)
        #expect(answer.sent(for: q).text == "  First\n  Second\n")
    }

    @Test func tapsTickAndPick() throws {
        for c in contract["toggle"].array {
            let question = try c["question"].decoded(FormQuestion.self)
            let answer = try c["answer"].decoded(FormAnswer.self).toggled(Int(c["option"].int!), in: question)
            #expect(answer == (try c["out"].decoded(FormAnswer.self)), "\(c["name"].string)")
        }
    }

    @Test func wordsGoWithTheTicksOrStandInstead() throws {
        for c in contract["write"].array {
            let question = try c["question"].decoded(FormQuestion.self)
            let answer = try c["answer"].decoded(FormAnswer.self).written(c["text"].string, in: question)
            #expect(answer == (try c["out"].decoded(FormAnswer.self)), "\(c["name"].string)")
        }
    }
}
