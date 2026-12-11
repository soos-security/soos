package org.soos.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * The origin and pairing-link rules of `LinkActivity` (GitHub #735, spec
 * AI/architect_spec_android_twa.md §3.1 step 4, matrix ATW3). Pure: no Android framework.
 *
 * `OriginPolicy.parse(raw)` returns the normalized origin `https://<host>` (lower-case host,
 * no trailing slash) or `null`: `https` only, a host ending in `.ts.net` with at least one label
 * before it, no path other than `/`, no port, user info, query or fragment.
 * `OriginPolicy.fromLink(link)` returns the validated origin of a
 * `soos://pair?origin=<URL-encoded origin>` link (exactly one `origin` parameter, nothing else)
 * or `null`. `OriginPolicy.pairQuestion(origin)` is the confirmation text.
 */
class OriginPolicyTest {
    private val host = "pc.tail1234.ts.net"
    private val origin = "https://$host"

    @Test
    fun acceptsATailnetHttpsOrigin() {
        assertEquals(origin, OriginPolicy.parse(origin))
        assertEquals(origin, OriginPolicy.parse("$origin/"))
        assertEquals("https://a.ts.net", OriginPolicy.parse("https://a.ts.net"))
        assertEquals(
            "https://my-pc.tail-net-1.ts.net",
            OriginPolicy.parse("https://my-pc.tail-net-1.ts.net"),
        )
    }

    @Test
    fun normalizesTheHostToLowerCase() {
        assertEquals(origin, OriginPolicy.parse("https://PC.Tail1234.TS.NET"))
        assertEquals(origin, OriginPolicy.parse("HTTPS://pc.tail1234.ts.net/"))
    }

    @Test
    fun refusesEverythingElse() {
        val refused = listOf(
            "",
            " ",
            host,
            "//$host",
            "http://$host",
            "ftp://$host",
            "javascript:alert(1)",
            "soos://pair",
            "https://$host:443",
            "https://$host:8443",
            "https://$host:",
            "https://user@$host",
            "https://user:secret@$host",
            "https://$host/path",
            "https://$host//",
            "https://$host/?",
            "https://$host?x=1",
            "https://$host/?x=1",
            "https://$host#frag",
            "https://$host/#",
            "https://$host.",
            "https://ts.net",
            "https://.ts.net",
            "https://evilts.net",
            "https://$host.evil.example",
            "https://evil.example",
            "https://evil.example/.ts.net",
            "https://pc..ts.net",
            "https://pc_x.ts.net",
            "https://pc tail.ts.net",
            "https://$host\n",
            " https://$host",
            "https://[::1]",
            "https://127.0.0.1",
            "https://" + "a".repeat(250) + ".ts.net",
        )
        for (raw in refused) {
            assertNull("must refuse <$raw>", OriginPolicy.parse(raw))
        }
    }

    @Test
    fun readsTheOriginOfAPairingLink() {
        assertEquals(origin, OriginPolicy.fromLink("soos://pair?origin=https%3A%2F%2F$host"))
        assertEquals(origin, OriginPolicy.fromLink("soos://pair?origin=https%3A%2F%2F$host%2F"))
    }

    @Test
    fun refusesAnyOtherLink() {
        val encoded = "https%3A%2F%2F$host"
        val refused = listOf(
            "",
            "soos://pair",
            "soos://pair?",
            "soos://pair?origin=",
            "soos://pair?origin=http%3A%2F%2F$host",
            "soos://pair?origin=https%3A%2F%2Fevil.example",
            "soos://pair?origin=$encoded&origin=$encoded",
            "soos://pair?origin=$encoded&code=ABCDE-FGHJK",
            "soos://pair?code=ABCDE-FGHJK",
            "soos://pair?origin=$encoded#frag",
            "soos://pair/x?origin=$encoded",
            "soos://pair:1?origin=$encoded",
            "soos://user@pair?origin=$encoded",
            "soos://unpair?origin=$encoded",
            "soos://PAIR.evil?origin=$encoded",
            "https://pair?origin=$encoded",
            "https://$host/?origin=$encoded",
            "intent://pair?origin=$encoded",
        )
        for (link in refused) {
            assertNull("must refuse <$link>", OriginPolicy.fromLink(link))
        }
    }

    @Test
    fun refusesConfusableAndEncodedHosts() {
        val label63 = "a".repeat(63)
        val refused = listOf(
            "https://p\u0441.tail1234.ts.net", // Cyrillic es, an IDN homograph
            "https://pc.tail1234.ts.net\u3002",
            "https://evil.example\\.ts.net",
            "https:\\\\pc.ts.net",
            "https://pc%2Etail1234.ts.net",
            "https://pc.tail1234.ts.net%2F",
            "https%3A%2F%2Fpc.tail1234.ts.net",
            "https://-pc.ts.net",
            "https://pc-.ts.net",
            "https://pc.-tail.ts.net",
            "https://${"a".repeat(64)}.ts.net",
            "https://pc\t.ts.net",
            "https://pc.ts.net\t",
            "\thttps://pc.ts.net",
            "https://pc .ts.net",
            "https:/pc.ts.net",
            "https:///pc.ts.net",
            "https://pc.ts.net\u0000",
            "https://pc+x.ts.net",
            // Valid labels, but the host exceeds 253 bytes (auditor C1: 253 + 8 input cap).
            "https://$label63.$label63.$label63.$label63.ts.net",
            "https://pc.ts.net" + "/".repeat(300),
        )
        for (raw in refused) {
            assertNull("must refuse <$raw>", OriginPolicy.parse(raw))
        }
        // The longest labels are still accepted when the host fits.
        assertEquals("https://$label63.ts.net", OriginPolicy.parse("https://$label63.ts.net"))
    }

    @Test
    fun decodesTheLinkExactlyOnceAndStrictly() {
        val refused = listOf(
            "soos://pair?origin=https%253A%252F%252Fpc.tail1234.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net%2",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net%zz",
            "soos://pair?origin=https%3A%2F%2Fpc%zz.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net%00",
            "soos://pair?origin=https%3A%2F%2Fpc%00.tail1234.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc+x.tail1234.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net+",
            "soos://pair?origin=https%3A%2F%2Fevil.example%40pc.ts.net",
            "soos://pair?origin=https%3A%2F%2Fevil.example@pc.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net%23x",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net%26origin%3Dx",
            "soos://pair?origin=https%3A%2F%2Fp%D1%81.tail1234.ts.net",
            "soos://pair?origin=https%3A%5C%5Cpc.tail1234.ts.net",
            "soos://pair?origin=https%3A%2F%2Fpc.tail1234.ts.net" + "%2F".repeat(5_000),
            "soos://pair?origin=https%3A%2F%2F" + "a".repeat(10_000) + ".ts.net",
        )
        for (link in refused) {
            assertNull("must refuse <${link.take(120)}>", OriginPolicy.fromLink(link))
        }
    }

    @Test
    fun theQuestionNamesTheHost() {
        assertEquals("Pair with $host?", OriginPolicy.pairQuestion(origin))
    }
}
