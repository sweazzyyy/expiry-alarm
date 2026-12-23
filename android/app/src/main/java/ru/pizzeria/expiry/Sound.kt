package ru.pizzeria.expiry

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import java.io.File
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.coroutines.resume
import org.json.JSONObject

/** Сигнал, свои записи и голос. Звучит как будильник, в том числе в беззвучном режиме. */
class Sound(private val context: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ALARM)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
        .build()
    private val ready = CompletableDeferred<Boolean>()
    private val tts: TextToSpeech = TextToSpeech(context.applicationContext) { ready.complete(it == TextToSpeech.SUCCESS) }
    private var job: Job? = null

    suspend fun hasRussian(): Boolean =
        withTimeoutOrNull(5000) { ready.await() } == true && tts.isLanguageAvailable(RUSSIAN) >= TextToSpeech.LANG_AVAILABLE

    fun play(settings: JSONObject, kind: String?, text: String?, chime: Boolean = true) {
        stop()
        job = scope.launch {
            val volume = settings.getDouble("volume").toFloat()
            var tail: MediaPlayer? = null
            try {
                if (chime) {
                    val c = Core.ask("chime", "name" to settings.getString("sound"), "dir" to context.cacheDir.path)
                    if (c.has("path")) {
                        tail = player(File(c.getString("path")), volume)?.also { it.start() }
                        delay(c.getLong("ms"))
                    }
                }
                val own = kind?.let { recording(context, it) }?.takeIf { it.exists() }
                if (own != null) playFile(own, volume) else if (text != null) speak(text, settings, volume)
            } finally {
                tail?.release()
            }
        }
    }

    fun stop() {
        job?.cancel()
        tts.stop()
    }

    fun release() {
        stop()
        tts.shutdown()
    }

    private fun player(file: File, volume: Float): MediaPlayer? = try {
        MediaPlayer().apply {
            setAudioAttributes(attributes)
            setDataSource(file.path)
            setVolume(volume, volume)
            prepare()
        }
    } catch (_: Exception) {
        null
    }

    private suspend fun playFile(file: File, volume: Float) {
        val p = player(file, volume) ?: return
        try {
            suspendCancellableCoroutine { done ->
                p.setOnCompletionListener { if (done.isActive) done.resume(Unit) }
                p.start()
            }
        } finally {
            p.release()
        }
    }

    private suspend fun speak(text: String, settings: JSONObject, volume: Float) {
        if (withTimeoutOrNull(5000) { ready.await() } != true) return
        val end = CompletableDeferred<Unit>()
        tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String?) {}
            override fun onDone(id: String?) = end.complete(Unit).let {}
            @Deprecated("Deprecated in Java")
            override fun onError(id: String?) = end.complete(Unit).let {}
        })
        tts.setAudioAttributes(attributes)
        tts.language = RUSSIAN
        tts.setSpeechRate(settings.getDouble("rate").toFloat())
        val params = Bundle().apply { putFloat(TextToSpeech.Engine.KEY_PARAM_VOLUME, volume) }
        tts.speak(text, TextToSpeech.QUEUE_FLUSH, params, "alarm")
        withTimeoutOrNull(60_000) { end.await() }
    }

    companion object {
        val RUSSIAN: Locale = Locale.forLanguageTag("ru-RU")
        fun recording(c: Context, kind: String) = File(c.filesDir, "voice-$kind")
    }
}
