package com.projectgraphite.understanding.app

import android.Manifest
import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import com.projectgraphite.understanding.Meaning
import com.projectgraphite.understanding.Understood
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject

class MainActivity : Activity() {
    private val worker = Executors.newSingleThreadExecutor()
    private val settings by lazy { Settings(this) }
    private val state by lazy { text(16f) }
    private val meant by lazy { text(16f) }
    private val key by lazy { text(16f).apply { setTextIsSelectable(true) } }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        Understanding.start(this)
        if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        val edge = (24 * resources.displayMetrics.density).toInt()
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(edge, edge, edge, edge)
            addView(text(26f).apply { setText(R.string.app_name) })
            addView(state)
            addView(
                EditText(context).apply {
                    setHint(R.string.try_it)
                    inputType = InputType.TYPE_CLASS_TEXT
                    imeOptions = EditorInfo.IME_ACTION_SEND
                    setOnEditorActionListener { view, _, _ -> ask(view.text.toString()).let { true } }
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT),
            )
            addView(meant)
            addView(
                Switch(context).apply {
                    setText(R.string.open)
                    textSize = 16f
                    isChecked = settings.open
                    setPadding(0, edge, 0, 0)
                    setOnCheckedChangeListener { _, open ->
                        settings.open = open
                        Understanding.start(context, Understanding.REOPEN)
                        showKey()
                    }
                },
            )
            addView(key)
        }
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(column)
        })
        showKey()
    }

    override fun onResume() {
        super.onResume()
        call("GET", "", null) { state.text = it?.let(::known) ?: getString(R.string.starting) }
    }

    override fun onDestroy() {
        worker.shutdownNow()
        super.onDestroy()
    }

    private fun known(found: String): String {
        val state = Json.decodeFromString<State>(found)
        val learned = (state.commands.toList() + state.skills.toList()).map { (name, lesson) -> getString(if (lesson.ready) R.string.knows else R.string.learns, name) }
        val questions = state.questions.map { (name, asked) -> getString(R.string.sees, name, asked.shown.values.sumOf { it.values.sum() }) }
        return (learned + questions).joinToString("\n").ifEmpty { getString(R.string.nothing) }
    }

    private fun ask(sentence: String) = call("GET", "", null) { found ->
        meant.text = ""
        val state = found?.let { Json.decodeFromString<State>(it) } ?: return@call
        ask(sentence, "commands", state.commands, ::guessed)
        ask(sentence, "skills", state.skills, ::understood)
    }

    private fun ask(sentence: String, kind: String, taught: Map<String, Lesson>, told: (String, String) -> String) = taught.filterValues(Lesson::ready).keys.forEach { name ->
        call("POST", "$kind/$name", buildJsonObject { put("text", JsonPrimitive(sentence)) }.toString()) { it?.let { answer -> meant.append(told(name, answer)) } }
    }

    private fun understood(name: String, answer: String): String {
        val understood = Json.decodeFromString<Understood>(answer)
        val steps = understood.steps.map { step -> "${step.id} ${percent(understood.sure)} ${step.with.map { (value, said) -> "$value: $said" }.joinToString()}" }
        return (listOf(name) + steps.ifEmpty { listOf(getString(if (understood.undo) R.string.take_back else R.string.no_skill)) }).joinToString("\n", postfix = "\n\n")
    }

    private fun guessed(name: String, answer: String): String {
        val meaning = Json.decodeFromString<Meaning>(answer)
        val guesses = meaning.guesses.map { guess -> "${guess.command} ${percent(guess.sure)} ${guess.values.map { (slot, value) -> "$slot: $value" }.joinToString()}" }
        return (listOf(name) + guesses + getString(R.string.no_command, percent(meaning.nothing))).joinToString("\n", postfix = "\n\n")
    }

    private fun percent(share: Float) = "${(share * 100).toInt()} %"

    private fun showKey() {
        key.text = if (settings.open) getString(R.string.key, settings.key) else ""
    }

    private fun call(method: String, path: String, body: String?, then: (String?) -> Unit) = worker.execute {
        val reply = try {
            val way = URL("http://127.0.0.1:$PORT/$path").openConnection() as HttpURLConnection
            way.requestMethod = method
            if (body != null) {
                way.doOutput = true
                way.setRequestProperty("Content-Type", "application/json")
                way.outputStream.use { it.write(body.toByteArray()) }
            }
            (if (way.responseCode < 400) way.inputStream else way.errorStream).bufferedReader().use { it.readText() }
        } catch (_: IOException) {
            null
        }
        runOnUiThread { then(reply) }
    }

    private fun text(size: Float) = TextView(this).apply { textSize = size }
}
