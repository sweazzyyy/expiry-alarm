package ru.pizzeria.expiry

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.SystemBarStyle
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.IntentCompat

class MainActivity : ComponentActivity() {
    /** Фото, присланное из другой программы через «Поделиться». */
    private val shared = mutableStateOf<Uri?>(null)
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { App.changed() }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        if (state == null) take(intent)
        if (Build.VERSION.SDK_INT >= 33) permission.launch(Manifest.permission.POST_NOTIFICATIONS)
        setContent { AppTheme { Root(shared) } }
    }

    override fun onNewIntent(i: Intent) {
        super.onNewIntent(i)
        take(i)
    }

    override fun onStart() {
        super.onStart()
        Sync.watch(this)
    }

    override fun onStop() {
        Sync.unwatch()
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        Alarms.schedule(this)
        App.changed()
    }

    private fun take(i: Intent?) {
        if (i?.action == Intent.ACTION_SEND) shared.value = IntentCompat.getParcelableExtra(i, Intent.EXTRA_STREAM, Uri::class.java)
    }
}
