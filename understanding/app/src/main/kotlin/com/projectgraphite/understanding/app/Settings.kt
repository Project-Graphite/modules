package com.projectgraphite.understanding.app

import android.content.Context
import android.util.Base64
import java.security.SecureRandom

class Settings(context: Context) {
    private val kept = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var open: Boolean
        get() = kept.getBoolean("open", false)
        set(value) = kept.edit().putBoolean("open", value).apply()

    val key: String
        get() = kept.getString("key", null) ?: Base64.encodeToString(ByteArray(18).also(SecureRandom()::nextBytes), Base64.URL_SAFE or Base64.NO_WRAP)
            .also { kept.edit().putString("key", it).apply() }
}
