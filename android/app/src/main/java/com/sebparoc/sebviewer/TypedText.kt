package com.sebparoc.sebviewer

/**
 * The keystrokes that turn [old] into [new] on the PC, where the cursor is after the text [after]
 * that follows them. [clusters] counts characters as people do: an emoji or an accented letter is
 * one Backspace, however many code units it takes.
 */
fun keystrokes(old: String, new: String, after: String, clusters: (String) -> Int): List<KeyOut> {
    val same = old.commonPrefixWith(new).length
    val removed = clusters(old.substring(same))
    val inserted = new.substring(same)
    if (removed == 0 && inserted.isEmpty()) return emptyList()
    val aside = clusters(after)
    return buildList {
        repeat(aside) { add(KeyOut.Key("Left")) }
        repeat(removed) { add(KeyOut.Key("BackSpace")) }
        inserted.split('\n').forEachIndexed { i, line ->
            if (i > 0) add(KeyOut.Key("Return"))
            if (line.isNotEmpty()) add(KeyOut.Text(line))
        }
        repeat(aside) { add(KeyOut.Key("Right")) }
    }
}
