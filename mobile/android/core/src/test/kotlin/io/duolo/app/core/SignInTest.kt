package io.duolo.app.core

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private val JsonElement.string get() = jsonPrimitive.content

/** mobile/contract/signin.json: the same samples as iOS. */
class SignInContractTest {
    private val contract = Repo.json("mobile/contract/signin.json")

    @Test
    fun challengeOfAVerifier() {
        for (c in contract.at("challenge").jsonArray) {
            assertEquals(c.at("challenge").string, BrowserSignIn.challenge(c.at("verifier").string))
        }
    }

    @Test
    fun verifiersAreFreshAndLongEnough() {
        val a = BrowserSignIn.verifier()
        assertEquals(contract.at("verifier").at("length").jsonPrimitive.int, a.length)
        assertTrue(a.all { it.isLetterOrDigit() || it == '-' || it == '_' })
        assertNotEquals(a, BrowserSignIn.verifier())
    }

    @Test
    fun whereTheBrowserStarts() {
        for (c in contract.at("start").jsonArray) {
            val server = PairingLink.serverUrl(c.at("server").string)!!
            assertEquals(c.at("url").string, BrowserSignIn.start(server, c.at("provider").string, c.at("challenge").string))
        }
    }

    @Test
    fun theLinkBack() {
        for (c in contract.at("callback").jsonArray) {
            val o = c.jsonObject
            val why = o["why"]?.string ?: o.getValue("link").string
            val got = BrowserSignIn.callback(o.getValue("link").string)
            when {
                o["ours"] == JsonPrimitive(false) -> assertNull(why, got)
                o["error"] != null -> assertEquals(why, BrowserSignIn.Callback.Failed(o.getValue("error").string), got)
                else -> assertEquals(why, BrowserSignIn.Callback.SignedIn(o.getValue("flow").string), got)
            }
        }
    }
}
