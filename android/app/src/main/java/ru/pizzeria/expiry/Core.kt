package ru.pizzeria.expiry

import org.json.JSONArray
import org.json.JSONObject

class CoreError(message: String) : Exception(message)

/** Логика на Rust, общая с версией для Windows. Запрос и ответ в JSON. */
object Core {
    init {
        System.loadLibrary("expiry_core")
    }

    private external fun call(input: ByteArray): ByteArray

    fun ask(op: String, vararg args: Pair<String, Any?>): JSONObject {
        val request = JSONObject().put("op", op)
        for ((k, v) in args) request.put(k, v)
        val answer = JSONObject(String(call(request.toString().toByteArray())))
        if (answer.has("error")) throw CoreError(answer.getString("error"))
        return answer.optJSONObject("ok") ?: JSONObject()
    }
}

fun JSONArray.objects(): List<JSONObject> = List(length()) { getJSONObject(it) }
fun JSONArray.strings(): List<String> = List(length()) { getString(it) }
fun JSONObject.list(key: String): List<JSONObject> = getJSONArray(key).objects()
