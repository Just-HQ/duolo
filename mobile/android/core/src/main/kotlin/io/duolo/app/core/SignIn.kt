package io.duolo.app.core

import kotlinx.serialization.Serializable
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

/** What a server asks of a phone before it pairs (`GET /v1/account/options`, docs/design/mobile-sign-in.md). */
@Serializable
data class SignInOptions(
    val required: Boolean,
    /** `apple`, `google`, `github`, `email`, in the order to show them. */
    val methods: List<String>,
) {
    companion object {
        /** A server from before accounts: phones pair without signing in. */
        val none = SignInOptions(false, emptyList())
    }
}

/** This phone signed in to a server. The token is the account's own session, apart from each computer's. */
@Serializable
data class Account(val server: String, val token: String, val email: String)

/** Where the phone keeps its accounts, one a server. */
interface AccountStore {
    fun load(server: String): Account?
    fun save(account: Account)
    fun remove(server: String)
}

/**
 * Signing in with Google or GitHub in the system browser. The phone opens [start] with the challenge of a verifier it
 * keeps; the browser comes back to `duolo://signed-in?flow=…`, and the phone takes its session with the verifier
 * ([ServerApi.exchange]). Samples in mobile/contract/signin.json.
 */
object BrowserSignIn {
    sealed interface Callback {
        data class SignedIn(val flow: String) : Callback

        /** An error code (`error.<code>`). */
        data class Failed(val code: String) : Callback
    }

    private val errors = setOf("signInFailed", "signInExpired")
    private val base64 = Base64.getUrlEncoder().withoutPadding()

    /** 32 random bytes, base64url. */
    fun verifier(): String = base64.encodeToString(ByteArray(32).also { SecureRandom().nextBytes(it) })

    fun challenge(verifier: String): String = base64.encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

    fun start(server: String, provider: String, challenge: String): String =
        "$server/v1/account/native/start?provider=${URLEncoder.encode(provider, "UTF-8")}&challenge=${URLEncoder.encode(challenge, "UTF-8")}"

    /** What a link back into the app says; null when it isn't one. */
    fun callback(link: String): Callback? {
        val uri = runCatching { URI(link) }.getOrNull() ?: return null
        if (!uri.scheme.equals("duolo", ignoreCase = true) || uri.host != "signed-in") return null
        val query = uri.rawQuery.orEmpty().split("&").mapNotNull {
            val (key, value) = it.split("=", limit = 2).takeIf { p -> p.size == 2 } ?: return@mapNotNull null
            key to URLDecoder.decode(value, "UTF-8")
        }.toMap()
        query["error"]?.let { return Callback.Failed(if (it in errors) it else "signInFailed") }
        val flow = query["flow"]?.takeIf { it.isNotEmpty() } ?: return Callback.Failed("signInFailed")
        return Callback.SignedIn(flow)
    }
}
