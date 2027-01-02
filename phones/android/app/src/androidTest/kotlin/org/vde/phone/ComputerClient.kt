package org.vde.phone

import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONObject

class ComputerClient(
    private val baseUrl: String = "http://10.0.2.2:23834",
) {
    fun start(
        fresh: Boolean = true,
        name: String = "Studio",
        port: Int = 23833,
        codeLives: Int = 300,
        place: String = "10.0.2.2",
    ): JSONObject =
        post(
            "/start",
            JSONObject()
                .put("fresh", fresh)
                .put("name", name)
                .put("port", port)
                .put("codeLives", codeLives)
                .put("place", place),
        )

    fun stop() {
        post("/stop", JSONObject())
    }

    fun killAndRestart(): JSONObject = post("/kill_and_restart", JSONObject())

    fun order(line: String) {
        post("/order", JSONObject().put("line", line))
    }

    fun drain() {
        post("/drain", JSONObject())
    }

    fun waitFor(prefix: String, timeoutSec: Double = 25.0): String {
        val response =
            post(
                "/wait",
                JSONObject()
                    .put("prefix", prefix)
                    .put("timeoutSec", timeoutSec),
                readTimeoutMs = ((timeoutSec + 10.0) * 1000.0).toInt(),
            )

        return response.getString("value")
    }

    fun makeLargeFile(name: String, sizeMb: Int): JSONObject =
        post(
            "/make_large_file",
            JSONObject().put("name", name).put("sizeMb", sizeMb),
            readTimeoutMs = 120_000,
        )

    fun verifyArrived(name: String, expectedSha256: String): JSONObject =
        post(
            "/verify_arrived",
            JSONObject().put("name", name).put("expectedSha256", expectedSha256),
            readTimeoutMs = 120_000,
        )

    private fun post(
        path: String,
        body: JSONObject,
        readTimeoutMs: Int = 35_000,
    ): JSONObject {
        val conn = URL("$baseUrl$path").openConnection() as HttpURLConnection

        conn.requestMethod = "POST"
        conn.connectTimeout = 10_000
        conn.readTimeout = readTimeoutMs
        conn.doOutput = true
        conn.setRequestProperty("Content-Type", "application/json")

        val bytes = body.toString().toByteArray(Charsets.UTF_8)

        conn.outputStream.use { it.write(bytes) }

        val code = conn.responseCode
        val text =
            (if (code in 200..299) conn.inputStream else conn.errorStream)
                ?.bufferedReader()
                ?.use { it.readText() }
                .orEmpty()

        conn.disconnect()

        if (code !in 200..299) {
            throw AssertionError("Harness $path failed ($code): $text")
        }

        return JSONObject(text)
    }
}
