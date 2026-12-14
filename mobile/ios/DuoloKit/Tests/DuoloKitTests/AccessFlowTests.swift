import Testing
@testable import DuoloKit

struct AccessFlowTests {
    @Test func interruptedGuideResumesAfterPairingOrCancellation() {
        #expect(AccessFlow.next(pairing: false, seen: false) == .guide)
        #expect(AccessFlow.next(pairing: true, seen: false) == .pairing)
        #expect(AccessFlow.next(pairing: false, seen: false) == .guide)
        #expect(AccessFlow.next(pairing: true, seen: true) == .pairing)
        #expect(AccessFlow.next(pairing: false, seen: true) == .none)
    }

    @Test func authorizationDenialAndReturnFromSettings() {
        #expect(PermissionAction.resolve(granted: false, canRequest: true) == .request)
        #expect(PermissionAction.resolve(granted: false, canRequest: false) == .settings)
        #expect(PermissionAction.resolve(granted: true, canRequest: false) == .granted)
        #expect(PermissionAction.resolve(granted: false, canRequest: false) == .settings)
    }
}
