package ru.pizzeria.expiry

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.net.Uri
import androidx.exifinterface.media.ExifInterface
import com.googlecode.tesseract.android.TessBaseAPI
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Читает русский текст с фото прямо на телефоне, интернет не нужен. */
object Ocr {
    class Result(val image: Bitmap, val lines: JSONArray, val text: String)

    suspend fun read(c: Context, uri: Uri): Result? = withContext(Dispatchers.Default) {
        val image = load(c, uri) ?: return@withContext null
        val api = TessBaseAPI()
        try {
            if (!api.init(data(c).path, "rus")) return@withContext null
            api.pageSegMode = TessBaseAPI.PageSegMode.PSM_SPARSE_TEXT
            api.setImage(image)
            val text = api.utF8Text ?: ""
            val lines = JSONArray()
            val level = TessBaseAPI.PageIteratorLevel.RIL_TEXTLINE
            val i = api.resultIterator
            if (i != null) {
                i.begin()
                do {
                    val line = i.getUTF8Text(level)?.trim().orEmpty()
                    val r = i.getBoundingRect(level)
                    if (line.isNotEmpty() && r != null) {
                        lines.put(JSONObject().put("text", line).put("x", r.left).put("y", r.top).put("w", r.width()).put("h", r.height()))
                    }
                } while (i.next(level))
                i.delete()
            }
            Result(image, lines, text.trim())
        } finally {
            api.recycle()
        }
    }

    /** Языковая модель нужна файлом, поэтому один раз копируем её из программы. */
    private fun data(c: Context): File {
        val dir = File(c.noBackupFilesDir, "tesseract")
        val file = File(dir, "tessdata/rus.traineddata")
        if (!file.exists()) {
            file.parentFile?.mkdirs()
            val tmp = File(file.path + ".tmp")
            c.assets.open("tessdata/rus.traineddata").use { a -> tmp.outputStream().use { a.copyTo(it) } }
            tmp.renameTo(file)
        }
        return dir
    }

    private fun load(c: Context, uri: Uri): Bitmap? = try {
        val open = { c.contentResolver.openInputStream(uri) }
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        open()?.use { BitmapFactory.decodeStream(it, null, size) }
        var step = 1
        while (maxOf(size.outWidth, size.outHeight) / (step * 2) >= 2400) step *= 2
        val raw = open()?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = step }) }
        raw?.let {
            val angle = open()?.use { s -> ExifInterface(s).rotationDegrees } ?: 0
            val scale = minOf(1f, 3000f / maxOf(it.width, it.height))
            val m = Matrix().apply { postScale(scale, scale); postRotate(angle.toFloat()) }
            Bitmap.createBitmap(it, 0, 0, it.width, it.height, m, true).copy(Bitmap.Config.ARGB_8888, false)
        }
    } catch (_: Exception) {
        null
    }
}
