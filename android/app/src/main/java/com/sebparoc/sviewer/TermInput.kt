package com.sebparoc.sviewer

import android.annotation.SuppressLint
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.widget.EditText

/**
 * The line under a pane where text is written on the phone, with all that its keyboard can do, before it goes to the PC.
 * (An Android text field and not Compose's: that one doesn't hear of a Backspace when it is empty.)
 */
@SuppressLint("AppCompatCustomView")
class TermInput(context: Context) : EditText(context) {
    /** Enter in a shell's line. In an agent's it begins another line, and the button sends. */
    var onEnter: () -> Unit = {}
    /** Backspace with nothing to erase here. */
    var onBackspace: () -> Unit = {}
    /** A character was typed while the panel's Ctrl or Alt is held; true if it was one for the PC. */
    var onShortcut: (String) -> Boolean = { false }
    var onChange: (String) -> Unit = {}

    /** Words for an agent, with the keyboard's corrections; or a command, which nobody may correct. */
    var words = false
        set(v) {
            if (field == v) return
            field = v
            setKind()
        }

    private var was = ""
    private var ours = false

    init {
        setKind()
        imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        background = null
        maxLines = 5
        addTextChangedListener(object : TextWatcher {
            private var typed: IntRange? = null

            override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) {
                was = s.subSequence(start, start + count).toString()
            }

            override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) {
                // keyboards replace the whole word for each letter of it: only what is new counts
                val now = s.subSequence(start, start + count).toString()
                val same = was.commonPrefixWith(now).length
                typed = if (now.length > same && was.length == same) start + same until start + now.length else null
            }

            override fun afterTextChanged(s: Editable) {
                if (ours) return
                val at = typed
                typed = null
                if (at != null) {
                    val text = s.substring(at.first, at.last + 1)
                    val enter = text == "\n" && !words
                    if (enter || TermKeys.isOne(text) && onShortcut(text)) {
                        ours = true
                        s.delete(at.first, at.last + 1)
                        ours = false
                        onChange(s.toString())
                        if (enter) onEnter()
                        return
                    }
                }
                onChange(s.toString())
            }
        })
    }

    private fun setKind() {
        val cursor = selectionStart
        val kind = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        inputType = kind or if (words) InputType.TYPE_TEXT_FLAG_AUTO_CORRECT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        else InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        if (cursor >= 0) setSelection(cursor.coerceAtMost(length()))
    }

    fun put(text: String) {
        setText(text)
        setSelection(length())
    }

    /** Writes [text] where the cursor is. */
    fun insert(text: String) {
        val (a, b) = selectionStart.coerceAtLeast(0) to selectionEnd.coerceAtLeast(0)
        ours = true
        editableText.replace(minOf(a, b), maxOf(a, b), text)
        ours = false
        onChange(editableText.toString())
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_DEL && length() == 0) {
            onBackspace()
            return true
        }
        return super.onKeyDown(keyCode, event)
    }
}
