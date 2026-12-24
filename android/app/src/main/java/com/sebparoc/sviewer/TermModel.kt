package com.sebparoc.sviewer

import org.json.JSONArray
import org.json.JSONObject

/*
 * The terminal section's side of the messages (PROTOCOL.md, "The terminal"): what S-term's panes on the PC say, and the
 * lines of the pane that is open.
 */

/**
 * A stretch of a line that looks one way. Colours: -1 is the theme's, 0 to 255 the palette's, and from [RGB] on 0xRRGGBB.
 * [taken] is how many columns it takes where that isn't one for each character.
 */
class Run(val text: String, val fg: Int = -1, val bg: Int = -1, val style: Int = 0, taken: Int = 0) {
    val even = taken == 0
    val cells = if (even) text.codePointCount(0, text.length) else taken

    companion object {
        const val RGB = 1 shl 24
        const val BOLD = 1
        const val FAINT = 2
        const val ITALIC = 4
        const val UNDERLINE = 8
        const val INVERSE = 16
        const val STRUCK = 32
    }
}

/** A line of a pane. [wraps]: it goes on in the next one. */
class Line(val number: Long, val wraps: Boolean, val runs: List<Run>) {
    val cells = runs.sumOf { it.cells }

    /** What stands in the columns [from] until [to]. */
    fun text(from: Int = 0, to: Int = Int.MAX_VALUE): String = buildString {
        var at = 0
        for (r in runs) {
            if (r.even) {
                val (a, b) = (from - at).coerceIn(0, r.cells) to (to - at).coerceIn(0, r.cells)
                if (a < b) append(r.text, r.text.offsetByCodePoints(0, a), r.text.offsetByCodePoints(0, b))
            } else if (at in from until to) append(r.text)
            at += r.cells
        }
    }
}

data class Cursor(val line: Long, val cell: Int, val shape: String)

/** An agent's question with its answers: [labels] for the buttons, the rest as the PC wants it back. */
data class Menu(val options: List<String>, val question: List<String>, val labels: List<String>)

/** A pane in the list. */
data class PaneInfo(
    val id: String, val name: String,
    /** Its project: the folder's name, the path it is known by and the git branch. */
    val place: String = "", val root: String = "", val branch: String? = null,
    val dir: String? = null, val inside: String? = null,
    /** The agent that runs there ("claude", "codex", "agy"), with its colour. */
    val tool: String? = null, val hue: String? = null,
    val state: String? = null, val unseen: Boolean = false, val msg: String? = null, val menu: Menu? = null,
    /** What a shell runs or ran last, and how that ended. */
    val ran: String? = null, val runs: Boolean = false, val code: Int? = null,
    /** Since when, in seconds of the PC's clock. */
    val since: Long? = null,
)

data class Folder(val dir: String, val name: String, val branch: String?)

/** What the PC says about its terminals. */
sealed interface Said {
    /** [state]: ok, or why there are none: closed, missing, old, off. */
    data class Panes(val state: String, val panes: List<PaneInfo>, val folders: List<Folder>) : Said

    class Screen(
        val pane: String, val n: Long, val epoch: Long, val cols: Int, val rows: Int,
        /** The number of the screen's first line, of the oldest there is, and from where on this message is complete. */
        val top: Long, val first: Long, val from: Long,
        val cursor: Cursor?,
        /** A full-screen program's own screen; whether the program takes the wheel, and taps. */
        val alt: Boolean, val wheel: Boolean, val tap: Boolean,
        /** The pane has this phone's size. */
        val held: Boolean,
        val lines: List<Line>,
    ) : Said

    class Back(val pane: String, val epoch: Long, val first: Long, val lines: List<Line>) : Said

    /** The pane that is open is no more. */
    data object Gone : Said
    data class Opened(val pane: String) : Said
    data class Trouble(val msg: String) : Said

    companion object {
        /** What [m] says, or null for what this app doesn't know. */
        fun of(m: JSONObject): Said? = when (m.optString("is")) {
            "panes" -> Panes(m.optString("state", "ok"), m.all("panes", ::pane), m.all("folders") {
                Folder(it.getString("dir"), it.getString("name"), it.text("branch"))
            })
            "screen" -> Screen(
                m.getString("pane"), m.getLong("n"), m.getLong("epoch"), m.getInt("cols"), m.getInt("rows"),
                m.getLong("top"), m.getLong("first"), m.getLong("from"),
                m.optJSONArray("cursor")?.let { Cursor(it.getLong(0), it.getInt(1), it.getString(2)) },
                m.optBoolean("alt"), m.optBoolean("wheel"), m.optBoolean("tap"), m.optBoolean("held"), lines(m),
            )
            "back" -> Back(m.getString("pane"), m.getLong("epoch"), m.getLong("first"), lines(m))
            "gone" -> Gone
            "opened" -> Opened(m.getString("pane"))
            "error" -> Trouble(m.optString("msg"))
            else -> null
        }

        private fun lines(m: JSONObject): List<Line> {
            val a = m.getJSONArray("lines")
            return List(a.length()) { i ->
                val l = a.getJSONArray(i)
                Line(l.getLong(0), l.getInt(1) != 0, List(l.length() - 2) { run(l.getJSONArray(it + 2)) })
            }
        }

        private fun run(r: JSONArray) = Run(r.getString(0), r.optInt(1, -1), r.optInt(2, -1), r.optInt(3, 0), r.optInt(4, 0))

        private fun pane(p: JSONObject) = PaneInfo(
            id = p.getString("pane"), name = p.optString("name"),
            place = p.text("place").orEmpty(), root = p.text("root").orEmpty(), branch = p.text("branch"),
            dir = p.text("dir"), inside = p.text("in"),
            tool = p.text("tool"), hue = p.optJSONArray("hue")?.optString(0),
            state = p.text("state"), unseen = p.optBoolean("unseen"), msg = p.text("msg"),
            menu = p.optJSONObject("menu")?.let { Menu(it.texts("options"), it.texts("question"), it.texts("labels")) },
            ran = p.text("ran"), runs = p.optBoolean("runs"), code = if (p.isNull("code")) null else p.optInt("code"),
            since = if (p.isNull("since")) null else p.optLong("since"),
        )

        /** (Android's `optString` makes a JSON null the word "null".) */
        private fun JSONObject.text(key: String): String? = if (isNull(key)) null else optString(key).ifEmpty { null }

        private fun JSONObject.texts(key: String): List<String> = optJSONArray(key)?.let { a -> List(a.length(), a::getString) }.orEmpty()

        private fun <T> JSONObject.all(key: String, one: (JSONObject) -> T): List<T> =
            optJSONArray(key)?.let { a -> List(a.length()) { one(a.getJSONObject(it)) } }.orEmpty()
    }
}

/** A place in a pane's text: the line, and the column between whose cells it is. */
data class Spot(val line: Long, val cell: Int) : Comparable<Spot> {
    override fun compareTo(other: Spot) = compareValuesBy(this, other, Spot::line, Spot::cell)
}

/**
 * The text of the open pane, as far as the phone has it. Lines are known by number, which holds within an epoch: after a
 * change of size, or when a full-screen program comes or goes, everything is sent again.
 */
class Doc {
    private val lines = HashMap<Long, Line>()
    var epoch = -1L; private set
    var cols = 0; private set
    var rows = 0; private set
    /** The number of the screen's first line, and of the oldest line there is. */
    var top = 0L; private set
    var first = 0L; private set
    /** The first line under the last one that has something. */
    var end = 0L; private set
    var cursor: Cursor? = null; private set
    var alt = false; private set
    var wheel = false; private set
    var tap = false; private set
    private var asked: LongRange? = null
    private var askedAt = 0L

    val empty get() = epoch < 0

    operator fun get(n: Long): Line? = lines[n]

    /** Returns true when it is a new count of lines: places in the old one mean nothing any more. */
    fun take(s: Said.Screen): Boolean {
        val new = s.epoch != epoch
        if (new) {
            lines.clear()
            asked = null
        } else if (s.from > top) {
            // these went by without being sent: what is here is how they were before
            for (n in top until minOf(s.from, top + rows)) lines.remove(n)
        }
        epoch = s.epoch; cols = s.cols; rows = s.rows; top = s.top
        cursor = s.cursor; alt = s.alt; wheel = s.wheel; tap = s.tap
        for (l in s.lines) lines[l.number] = l
        forgetUntil(s.first)
        end = if (alt) top + rows else {
            val used = (top + rows - 1 downTo top).firstOrNull { !lines[it]?.runs.isNullOrEmpty() } ?: (top - 1)
            maxOf(used, cursor?.line ?: 0, top) + 1
        }
        return new
    }

    fun take(b: Said.Back) {
        asked = null
        if (b.epoch != epoch) return
        for (l in b.lines) if (l.number < top) lines[l.number] = l
        forgetUntil(b.first)
    }

    private fun forgetUntil(first: Long) {
        if (first > this.first && lines.size > rows) lines.keys.removeAll { it < first }
        this.first = first
    }

    /** The lines to ask the PC for, so that [from] to [to] can be shown, with some above them; null if none, or on the way. */
    fun missing(from: Long, to: Long, now: Long): LongRange? {
        if (asked != null && now - askedAt < ASK_AGAIN_MS) return null
        val seen = maxOf(from, first)..minOf(to, top - 1)
        val last = seen.last.downTo(seen.first).firstOrNull { it !in lines } ?: return null
        var start = last
        while (start > first && last - start < AT_ONCE - 1 && start - 1 !in lines) start--
        askedAt = now
        return (start..last).also { asked = it }
    }

    /** The text from [a] to [b], in which a line that was only broken to fit is one. */
    fun text(a: Spot, b: Spot): String = buildString {
        for (n in a.line..b.line) {
            val l = lines[n]
            val from = if (n == a.line) a.cell else 0
            val to = if (n == b.line) b.cell else Int.MAX_VALUE
            append(l?.text(from, to).orEmpty())
            if (n == b.line) break
            // blanks at the end of a line aren't sent; in the middle of a broken one they count
            if (l != null && l.wraps) repeat(cols - maxOf(l.cells, from)) { append(' ') } else append('\n')
        }
    }

    /** The first and last line of the text that line [n] is part of. */
    private fun whole(n: Long): LongRange {
        var (a, b) = n to n
        while (n - a < MAX_WRAPS && lines[a - 1]?.wraps == true) a--
        while (b - n < MAX_WRAPS && lines[b]?.wraps == true && (b + 1) in lines) b++
        return a..b
    }

    /** The characters of [range], each with the place it is at. */
    private fun chars(range: LongRange): List<Pair<Spot, String>> = buildList {
        for (n in range) {
            val l = lines[n] ?: continue
            var at = 0
            for (r in l.runs) {
                if (!r.even) { add(Spot(n, at) to r.text); at += r.cells; continue }
                var i = 0
                while (i < r.text.length) {
                    val next = r.text.offsetByCodePoints(i, 1)
                    add(Spot(n, at++) to r.text.substring(i, next))
                    i = next
                }
            }
            if (l.wraps) while (at < cols) add(Spot(n, at++) to " ")
        }
    }

    /** The word at [spot], or that cell. */
    fun word(spot: Spot): Pair<Spot, Spot> {
        val all = chars(whole(spot.line))
        val i = all.indexOfLast { it.first <= spot }
        val one = spot to spot.copy(cell = spot.cell + 1)
        if (i < 0 || all[i].first.line != spot.line || !inWord(all[i].second)) return one
        var (a, b) = i to i
        while (a > 0 && inWord(all[a - 1].second)) a--
        while (b < all.lastIndex && inWord(all[b + 1].second)) b++
        return all[a].first to all[b].first.let { it.copy(cell = it.cell + 1) }
    }

    private fun inWord(c: String) = c.isNotBlank() && c !in NOT_IN_WORDS

    /** The web address at [spot]. */
    fun link(spot: Spot): String? {
        val all = chars(whole(spot.line))
        val text = StringBuilder()
        val at = IntArray(all.size) { i -> text.length.also { text.append(all[i].second) } }
        val i = all.indexOfFirst { it.first == spot }.takeIf { it >= 0 } ?: return null
        return LINK.findAll(text).firstNotNullOfOrNull { m ->
            val url = trimLink(m.value)
            url.takeIf { at[i] in m.range.first until m.range.first + url.length }
        }
    }

    /** The last lines of the screen, for who hears them instead of seeing them. */
    fun aloud(): String = (maxOf(top, end - 12) until end).mapNotNull { lines[it]?.text()?.trim() }.filter { it.isNotEmpty() }.joinToString("\n")

    companion object {
        /** The PC sends no more than this many old lines in one go. */
        const val AT_ONCE = 400
        private const val ASK_AGAIN_MS = 2000
        private const val MAX_WRAPS = 40
        private const val NOT_IN_WORDS = "\"'`()[]{}<>|,;│┃"
        private val LINK = Regex("""https?://[^\s<>"'`│┃]+""")

        /** An address in a sentence, without what belongs to the sentence. */
        fun trimLink(url: String): String {
            var s = url
            while (true) {
                val c = s.last()
                val open = when (c) { ')' -> '('; ']' -> '['; '}' -> '{'; else -> null }
                if (c in ".,;:!?*" || open != null && s.count { it == c } > s.count { it == open }) s = s.dropLast(1) else return s
            }
        }
    }
}
