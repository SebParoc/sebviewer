package com.sebparoc.sviewer

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TermModelTest {
    private fun line(n: Long, text: String, wraps: Boolean = false) = Line(n, wraps, if (text.isEmpty()) emptyList() else listOf(Run(text)))

    private fun screen(
        lines: List<Line>, top: Long = 0, first: Long = 0, from: Long = top, epoch: Long = 1, cols: Int = 10, rows: Int = 5,
        cursor: Cursor? = null, alt: Boolean = false,
    ) = Said.Screen("1:1", 1, epoch, cols, rows, top, first, from, cursor, alt, false, false, true, lines)

    @Test
    fun aScreenAsThePcSendsIt() {
        val m = """{"t":"term","is":"screen","pane":"7:2","n":3,"epoch":9,"cols":40,"rows":12,"top":100,"first":20,"from":98,
            "cursor":[101,2,"bar"],"alt":false,"wheel":false,"tap":true,"held":true,
            "lines":[[100,1,["a"],["b",1,-1,1],["日",-1,4,0,2],["é"]],[101,0]]}"""
        val s = Said.of(JSONObject(m)) as Said.Screen
        assertEquals(listOf(100L, 20L, 98L), listOf(s.top, s.first, s.from))
        assertEquals(Cursor(101, 2, "bar"), s.cursor)
        assertTrue(s.tap && s.held && !s.alt)
        val l = s.lines[0]
        assertTrue(l.wraps)
        assertEquals(5, l.cells)
        assertEquals("ab日é", l.text())
        assertEquals("b日", l.text(1, 3))
        assertEquals("é", l.text(4))
        assertEquals(listOf(1, -1, 1), l.runs[1].let { listOf(it.fg, it.bg, it.style) })
        assertEquals(0, s.lines[1].cells)
    }

    @Test
    fun theListAsThePcSendsIt() {
        val m = """{"is":"panes","state":"ok","folders":[{"dir":"/p","name":"p","branch":null}],"panes":[
            {"pane":"7:1","name":"Fix it","place":"p","root":"/p","branch":"main","tool":"claude","hue":["#aa0000","#bb0000"],"state":"blocked",
             "since":5,"unseen":true,"msg":"May I?","menu":{"options":["1. Yes","2. No"],"question":["May I?"],"labels":["Yes","No"]}},
            {"pane":"7:2","name":"src","branch":null,"ran":"make","runs":false,"code":2,"since":null}]}"""
        val s = Said.of(JSONObject(m)) as Said.Panes
        assertEquals(Folder("/p", "p", null), s.folders.single())
        assertEquals("#aa0000", s.panes[0].hue)
        assertEquals(listOf("Yes", "No"), s.panes[0].menu!!.labels)
        assertEquals(PaneInfo("7:2", "src", ran = "make", code = 2), s.panes[1])
        assertNull(Said.of(JSONObject("""{"is":"something new"}""")))
    }

    @Test
    fun linesStayUntilAnotherCountBegins() {
        val d = Doc()
        assertTrue(d.take(screen(listOf(line(0, "one"), line(1, "two"), line(2, ""), line(3, ""), line(4, "")))))
        assertEquals("up to the last line that has something", 2L, d.end)
        assertFalse(d.take(screen(listOf(line(5, "six")), top = 1, from = 0, cursor = Cursor(5, 0, "bar"))))
        assertEquals("one", d[0]!!.text())
        assertEquals(6L, d.end)
        d.take(screen(emptyList(), top = 1, first = 1))
        assertNull("the PC has it no more either", d[0])
        assertTrue(d.take(screen(listOf(line(0, "new")), epoch = 2)))
        assertNull(d[1])
        d.take(screen(listOf(line(0, "vim")), epoch = 3, alt = true))
        assertEquals("a full screen is shown whole", 5L, d.end)
    }

    @Test
    fun whatWentByUnsentIsAskedFor() {
        val d = Doc()
        d.take(screen((0L..4L).map { line(it, "old $it") }))
        d.take(screen((800L..1004L).map { line(it, "$it") }, top = 1000, from = 800))
        assertNull("how it was before", d[3])
        assertNull(d.missing(990, 1004, 0))
        assertEquals("a piece at a time, from below", 400L..799L, d.missing(700, 810, 0))
        assertNull("it is on its way", d.missing(700, 810, 100))
        assertEquals("it never came", 400L..799L, d.missing(700, 810, 3000))
        d.take(Said.Back("1:1", 1, 300, (400L..799L).map { line(it, "$it") }))
        assertEquals("500", d[500]!!.text())
        assertEquals("not older than what there is", 300L..399L, d.missing(0, 420, 3100))
        d.take(Said.Back("1:1", 7, 300, listOf(line(350, "of another count"))))
        assertNull(d[350])
    }

    @Test
    fun aBrokenLineIsCopiedWhole() {
        val d = Doc()
        d.take(screen(listOf(line(0, "ls 'my", true), line(1, "file'"), line(2, "done"))))
        assertEquals("ls 'my    file'\ndone", d.text(Spot(0, 0), Spot(2, 4)))
        assertEquals("fi", d.text(Spot(1, 0), Spot(1, 2)))
        assertEquals("file'\nd", d.text(Spot(1, 0), Spot(2, 1)))
    }

    @Test
    fun wordsAndAddresses() {
        val d = Doc()
        d.take(screen(listOf(line(0, "at https:/", true), line(1, "/a.b/c(d))", true), line(2, ". \"cat x\"")), cols = 10))
        assertEquals("https://a.b/c(d)", d.link(Spot(0, 5)))
        assertEquals("https://a.b/c(d)", d.link(Spot(1, 3)))
        assertNull(d.link(Spot(0, 1)))
        assertNull(d.link(Spot(2, 0)))
        assertEquals(Spot(2, 3) to Spot(2, 6), d.word(Spot(2, 4)))
        assertEquals("a blank is itself", Spot(2, 6) to Spot(2, 7), d.word(Spot(2, 6)))
        assertEquals("past the end too", Spot(4, 7) to Spot(4, 8), d.word(Spot(4, 7)))
        assertEquals("http://x/y", Doc.trimLink("http://x/y).,"))
        assertEquals("http://x/y_(z)", Doc.trimLink("http://x/y_(z)"))
    }

    @Test
    fun keysHaveSTermsNames() {
        val m = Modifiers { _, _ -> }
        m.toggle("Control_L"); m.lock("Shift_L")
        assertEquals(TermKeys.CTRL + TermKeys.SHIFT, TermKeys.held(m))
        assertEquals("ArrowUp", TermKeys.key("Up").getString("key"))
        assertEquals("F5", TermKeys.key("F5").getString("key"))
        assertEquals("c", TermKeys.key("c", 4).getString("key"))
        assertTrue(TermKeys.isOne("😀") && !TermKeys.isOne("ab") && !TermKeys.isOne(""))
    }
}
