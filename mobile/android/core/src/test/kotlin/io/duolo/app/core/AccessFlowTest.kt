package io.duolo.app.core

import org.junit.Assert.assertEquals
import org.junit.Test

class AccessFlowTest {
    @Test fun interruptedGuideResumesAfterPairing() {
        assertEquals(AccessFlow.Pairing, AccessFlow.next(pairing = true, seen = false))
        assertEquals(AccessFlow.Guide, AccessFlow.next(pairing = false, seen = false))
        assertEquals(AccessFlow.None, AccessFlow.next(pairing = false, seen = true))
    }

    @Test fun firstDenialPermanentDenialAndReturnFromSettings() {
        assertEquals(PermissionAction.Request, PermissionAction.resolve(false, false, false))
        assertEquals(PermissionAction.Request, PermissionAction.resolve(false, true, true))
        assertEquals(PermissionAction.Settings, PermissionAction.resolve(false, true, false))
        assertEquals(PermissionAction.Granted, PermissionAction.resolve(true, true, false))
        assertEquals(PermissionAction.Settings, PermissionAction.resolve(false, false, false, supportsRequest = false))
    }
}
