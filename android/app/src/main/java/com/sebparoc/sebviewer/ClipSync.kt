package com.sebparoc.sebviewer

/**
 * Which clipboard text still has to cross to the PC.
 *
 * Only what is copied on the phone during the session goes over by itself: older text would replace
 * what was copied on the PC in the meantime. [startedAt] and the other times are
 * [System.currentTimeMillis], as the clipboard's own timestamps are.
 */
class ClipSync(startedAt: Long) {
    private var seenAt = startedAt
    /** What the PC's clipboard holds, as far as the phone knows. */
    private var onPc: String? = null

    /** Whether a text copied on the phone at [copiedAt] is new. Asked before the text is read. */
    fun isNew(copiedAt: Long) = copiedAt > seenAt

    /** The phone's clipboard holds [text]. True when the PC has to be sent it. */
    fun offer(text: String, copiedAt: Long): Boolean {
        seenAt = maxOf(seenAt, copiedAt)
        if (text == onPc) return false
        onPc = text
        return true
    }

    /** The PC sent [text], and it is on the phone's clipboard since [now]. */
    fun received(text: String, now: Long) {
        onPc = text
        seenAt = maxOf(seenAt, now)
    }

    /** The PC's clipboard may have changed while nobody listened. */
    fun disconnected() {
        onPc = null
    }

    companion object {
        /** The host drops a client whose message is over 1 MiB, JSON escapes included. */
        private const val LIMIT = 1_000_000

        fun fits(text: String): Boolean {
            if (text.length > LIMIT) return false
            var bytes = 0
            for (c in text) {
                bytes += when {
                    c == '"' || c == '\\' || c == '/' || c == '\n' || c == '\t' || c == '\r' -> 2
                    c.code < 0x20 || c.code in 0x2000..0x20FF -> 6
                    c.code < 0x80 -> 1
                    c.code < 0x800 -> 2
                    else -> 3
                }
                if (bytes > LIMIT) return false
            }
            return true
        }
    }
}
