package io.duolo.app.core

import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import org.junit.Assert.assertEquals
import org.junit.Test

class DemoRelayTest {
    @Test
    fun usesAuthenticatedPostsForDemoFrames() = runBlocking {
        val demo = Repo.json("mobile/contract/behavior.json").at("demoRelay")
        val token = demo.at("tokenPrefix").jsonPrimitive.content + "test"
        val http = defaultHttp().newBuilder().addInterceptor { chain ->
            val request = chain.request()
            val text = Buffer().apply { request.body!!.writeTo(this) }.readUtf8()
            val valid = request.method == "POST" && request.url.encodedPath == demo.at("path").jsonPrimitive.content &&
                request.header("authorization") == "Bearer $token"
            val first = WireJson.parseToJsonElement(text) == demo.at("open")
            Response.Builder().request(request).protocol(Protocol.HTTP_1_1).message("demo")
                .code(if (!valid) 400 else if (first) 200 else 401)
                .body("""["hello","next"]""".toResponseBody()).build()
        }.build()
        val connection = OkHttpTransport(http).open("https://example.org/demo", token)
        try {
            withTimeout(5000) {
                assertEquals("hello", connection.receive())
                assertEquals("next", connection.receive())
                connection.send(RelayFrames.ping())
                val closed = runCatching { connection.receive() }.exceptionOrNull() as RelayClosed
                assertEquals(4401, closed.code)
            }
        } finally {
            connection.close()
        }
    }
}
