# Draws the slats of the soos lock screen with the logo on them, for the top of ./setup.sh.
#
#   LC_ALL=C awk -v rows=24 -v cols=80 -v head=6 -v left=2 -v scale=1 -v depth=24 -f scripts/setup_slats.awk
#
# rows, cols: the window. head: rows of the band. left: columns before the logo. scale: size of a
# pixel of the logo (1: half a cell, 2: two cells). depth: 24 for true colour, 8 for 256 colours.
# Prints the band, its two corners, then the colours of the progress line, one per line: 16 for the
# head of the line that fills, 16 for the light that passes.
#
# With open=1 it plays the opening instead: the slats cover the window, the logo writes itself, then
# they rise one after the other from the centre and become the band. Standard input holds one line
# for each row of the page, which is written once every slat is past it.

# The parameters of a terminal colour, a (red, green, blue) to b mixed by t (0 to 1).
function mix(a, b, t,    p, q, i, v, near, text) {
    split(a, p, " "); split(b, q, " ")
    near = 16; text = "2"
    for (i = 1; i <= 3; i++) {
        v = int(p[i] + (q[i] - p[i]) * t + 0.5)
        text = text ";" v
        # The levels of the 6 x 6 x 6 cube are 0, 95, 135, 175, 215 and 255.
        near = near * (i > 1 ? 6 : 1) + (i > 1 ? 0 : -16) + (v < 48 ? 0 : v < 115 ? 1 : int((v - 35) / 40))
    }
    return depth == 24 ? text : "5;" (near + 16)
}
function clamp(x) { return x < 0 ? 0 : x > 1 ? 1 : x }

# The colour of a slat at the height y (0 at its top, 1 at its end) when its light stands at `light`.
function shade(place, y, light,    i) {
    i = int((y - 1.03 * (1 - light)) / (0.9 + 0.12 * place) * 63 + 0.5)
    return slat[place, i < 0 ? 0 : i > 63 ? 63 : i]
}

# One row of the window. In half rows: ends[i], where slat i ends, and mark[i], where its logo starts.
# Below the slats, the page is pale.
function row_text(row, columns,    i, x, to, k, y, at, text, pen, last, c, m, ink) {
    text = last = ""
    for (i = 0; i < 12; i++) {
        place = i < 6 ? i : 11 - i
        x = int(cols * i / 12); to = int(cols * (i + 1) / 12)
        for (k = 0; k < 2; k++) {
            y = 2 * row - 2 + k
            c[k] = y < ends[i] ? shade(place, (y + 0.5) / ends[i], light[place]) : pale
            m[k] = y < ends[i] ? int((y - mark[i]) / scale + 12) - 12 : -1
        }
        for (; x < to; x++) {
            at = x < left ? 0 : int((x - left) / scale) + 1
            for (k = 0; k < 2; k++) {
                ink[k] = c[k]
                if (at > 0 && at <= columns && m[k] >= 0 && m[k] < 12) {
                    y = substr(logo[m[k]], at, 1)
                    if (y == "W") ink[k] = pale
                    else if (y == "L") ink[k] = bright
                }
            }
            pen = "\033[38;" ink[1] ";48;" ink[0] "m"
            if (pen != last) { text = text pen; last = pen }
            text = text (ink[0] == ink[1] ? " " : "▄")
        }
    }
    return "\033[" row ";1H" text
}

# The band ends in two round corners.
function corners() {
    return "\033[0;38;" shade(0, 1, rest[0]) ";48;" pale "m\033[" (head + 1) ";1H▛\033[" (head + 1) ";" cols "H▜"
}

# The opening at the time t, in milliseconds. Only what changed is written.
function step(t,    i, p, e, r, text, out, high, columns) {
    columns = int(76 * clamp(t / 500))
    # The light goes up for the start, then back down to its rest.
    p = t < 1200 ? clamp((t - 640) / 260) : clamp((1800 - t) / 600)
    for (i = 0; i < 6; i++) light[i] = rest[i] + (0.66 - rest[i]) * p
    high = 0
    for (i = 0; i < 12; i++) {
        # 0.6 s for each slat, 60 ms apart, slow at both ends.
        p = clamp((t - 900 - (i < 6 ? 5 - i : i - 6) * 60) / 600)
        e = p < 0.5 ? 4 * p * p * p : 1 - 4 * (1 - p) * (1 - p) * (1 - p)
        ends[i] = int(2 * rows - 2 * (rows - head) * e + 0.5)
        mark[i] = int((rows - 6 * scale) * (1 - e) + 0.5)
        if (ends[i] > high) high = ends[i]
    }
    out = ""
    for (r = 1; r <= rows; r++) {
        if (2 * r - 2 >= high) text = "\033[" r ";1H" page[r]
        else text = row_text(r, columns)
        if (text != drawn[r]) { out = out text; drawn[r] = text }
    }
    printf "%s", out
    fflush()
}

BEGIN {
    blue = "0 71 187"; pink = "229 155 220"; white = "237 241 255"
    pale = depth == 24 ? mix(white, white, 0) : "5;255"
    bright = mix("255 214 245", white, 0)
    split("0.34 0.2 0.27 0.13 0.22 0.1", list, " ")
    split(blue ",10 80 197,0 67 177", base, ",")
    for (i = 0; i < 6; i++) {
        rest[i] = light[i] = list[i + 1]
        turn = (0.62 + 0.066 * i) / (0.9 + 0.12 * i) # where the pink is full
        for (k = 0; k < 64; k++)
            slat[i, k] = k / 63 < turn ? mix(base[i % 3 + 1], pink, k / 63 / turn) \
                : mix(pink, white, (k / 63 - turn) / (1 - turn))
    }
    # The wordmark (W) and the propeller of the brand (L), as pixels.
    n = split( \
        "............................................................................ " \
        "............................................................................ " \
        ".WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW...........L.... " \
        "WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW..........L.... " \
        "WW..............WW.........WW...WW.........WW...WW.....................LL... " \
        "WWWWWWWWWWWW....WW.........WW...WW.........WW...WWWWWWWWWWWW...........LLLL. " \
        ".WWWWWWWWWWWW...WW.........WW...WW.........WW....WWWWWWWWWWWW......LLLLLLLLL " \
        "...........WW...WW.........WW...WW.........WW..............WW.......LLLL.... " \
        "WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW...WWWWWWWWWWWWW.........LL.... " \
        ".WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW.....WWWWWWWWWWW...........L.... " \
        ".......................................................................L.... " \
        "............................................................................", list, " ")
    for (i = 0; i < n; i++) logo[i] = list[i + 1]

    if (open) {
        for (r = 1; r <= rows; r++) if ((getline page[r]) <= 0) page[r] = ""
        for (t = 0; t < 1800; t += 35) { step(t); system("sleep 0.03") }
        step(1800)
        printf "%s", corners()
        exit
    }
    for (i = 0; i < 12; i++) { ends[i] = 2 * head; mark[i] = 0 }
    for (r = 1; r <= head; r++) printf "%s", row_text(r, 76)
    print ""
    print corners()
    for (i = 0; i < 16; i++) print mix(pink, blue, i / 15)
    for (i = 0; i < 16; i++) print mix("120 120 214", "220 228 252", i / 15)
}
