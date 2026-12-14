package io.duolo.app.core

enum class AccessFlow {
    Pairing, Guide, None;

    companion object {
        fun next(pairing: Boolean, seen: Boolean) = when {
            pairing -> Pairing
            seen -> None
            else -> Guide
        }
    }
}

enum class PermissionAction {
    Request, Settings, Granted;

    companion object {
        fun resolve(granted: Boolean, asked: Boolean, canAskAgain: Boolean, supportsRequest: Boolean = true) = when {
            granted -> Granted
            supportsRequest && (!asked || canAskAgain) -> Request
            else -> Settings
        }
    }
}
