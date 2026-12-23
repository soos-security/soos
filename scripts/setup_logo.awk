# Draws the soos wordmark and its star with block characters, for the band of ./setup.sh.
#
#   LC_ALL=C awk -v rows=4 -v band='5;25' -v pale='5;255' -v pink='5;176' -f scripts/setup_logo.awk
#
# rows: height of the wordmark, which is 16 times wider. band, pale, pink: colours, as the
# parameters that follow 38 or 48 in a terminal colour sequence.
# Prints one piece per line: the wordmark, 16 pieces of `rows` cells for each of its rows; then the
# star at rest, after an eighth and after a quarter turn, `rows` + 2 lines of 2 * (`rows` + 1) cells
# each. The shapes are drawn from the contours of the app, so they are sharp at every size: each
# cell gets the character nearest to the 8 x 24 points it covers, without shades. slant=1 is for a
# terminal that draws the characters cut by a slanted line itself: the contour then goes from cell
# to cell through the ends of those lines, so it has no steps.

function edge(x, y) {
    if (y != py) { ex[ne] = px; ey[ne] = py; fx[ne] = x; fy[ne] = y; ne++ }
    px = x; py = y
}

# Adds a contour: scaled by sx and sy, turned by (co, si) about (cx, cy), moved to (ox, oy).
function contour(path,    t, n, i, k, c, x, y, u, v) {
    gsub(/[MLHVCZ]/, " & ", path)
    n = split(path, t, " ")
    c = ""
    for (i = 1; i <= n; ) {
        if (t[i] ~ /^[MLHVCZ]$/) c = t[i++]
        if (c == "Z") continue
        if (c == "C") {
            for (k = 1; k <= 8; k++) {
                u = k / 8; v = 1 - u
                place(v*v*v*x + 3*v*v*u*t[i] + 3*v*u*u*t[i+2] + u*u*u*t[i+4],
                      v*v*v*y + 3*v*v*u*t[i+1] + 3*v*u*u*t[i+3] + u*u*u*t[i+5])
            }
            x = t[i+4]; y = t[i+5]; i += 6
            continue
        }
        if (c != "V") x = t[i++]
        if (c != "H") y = t[i++]
        if (c == "M") { first_x = wx = X(x, y); first_y = wy = Y(x, y); px = near_x(wx); py = near_y(wy) }
        else if (c == "L" && slant) long_line(X(x, y), Y(x, y))
        else place(x, y)
    }
    walk(first_x, first_y); edge(near_x(first_x), near_y(first_y))
}
function X(x, y) { return ox + sx * ((x - cx) * co - (y - cy) * si) }
function Y(x, y) { return oy + sy * ((x - cx) * si + (y - cy) * co) }
function place(x, y) { walk(X(x, y), Y(x, y)) }

# The slanted lines end at the halves of the upper and lower sides of a cell and at the thirds of
# its left and right sides. The nearest ones, the same on both sides of the centre (mx, my).
function near(u, middle, n,    d) {
    if (!slant) return u
    d = (u - middle) * n
    return middle + (d < 0 ? -int(0.499999 - d) : int(d + 0.499999)) / n
}
function near_x(x) { return near(x, mx, 2) }
function near_y(y) { return near(y, my, 3) }

# Continues the contour to (x, y): with slant, through the points where it enters a cell.
function walk(x, y,    i, g, t) {
    if (slant && x != wx && y != wy) {
        nenter = 0
        for (g = int((wx < x ? wx : x) - 0.000001); g <= wx || g <= x; g++) {
            t = (g - wx) / (x - wx)
            if (t >= 0 && t <= 1) enter(t, g, near_y(wy + t * (y - wy)))
        }
        for (g = int((wy < y ? wy : y) - 0.000001); g <= wy || g <= y; g++) {
            t = (g - wy) / (y - wy)
            if (t >= 0 && t <= 1) enter(t, near_x(wx + t * (x - wx)), g)
        }
        for (i = 0; i < nenter; i++) edge(enter_x[i], enter_y[i])
    } else {
        edge(near_x(wx), near_y(wy)); edge(near_x(x), near_y(y))
    }
    wx = x; wy = y
}
function enter(t, x, y,    j) {
    for (j = nenter++; j > 0 && at[j-1] > t; j--) {
        at[j] = at[j-1]; enter_x[j] = enter_x[j-1]; enter_y[j] = enter_y[j-1]
    }
    at[j] = t; enter_x[j] = x; enter_y[j] = y
}
# The long lines of the S: a third of a cell down every two cells, the nearest slope that keeps an
# even rhythm. The small shift settles which of the two cells is the slanted one.
function long_line(x, y,    shift) {
    shift = x < wx ? 0.001 : -0.001
    wy = y + (wx - x) / 6 + shift
    walk(x, y + shift)
    wy = y
}

# Fills the contours (even-odd) into h rows of w cells and prints them in pieces of `piece` cells.
function fill(w, h, piece,    r, q, y, i, j, k, n, a, b, x, cell) {
    split("", total); split("", point)
    for (q = 0; q < h * 24; q++) {
        y = (q + 0.5) / 24; r = int(q / 24); n = 0
        for (i = 0; i < ne; i++)
            if ((ey[i] <= y) != (fy[i] <= y)) {
                x = ex[i] + (y - ey[i]) * (fx[i] - ex[i]) / (fy[i] - ey[i])
                for (j = n++; j > 0 && at[j-1] > x; j--) at[j] = at[j-1]
                at[j] = x
            }
        for (i = 0; i + 1 < n; i += 2) {
            a = int(at[i] * 8 + 0.5); b = int(at[i+1] * 8 + 0.499999)
            if (a < 0) a = 0
            if (b > w * 8) b = w * 8
            for (k = a; k < b; k++) {
                cell = r * w + int(k / 8)
                total[cell]++; point[cell, k % 8, q % 24]
            }
        }
    }
    for (r = 0; r < h; r++)
        for (i = 0; i < w; i += piece) {
            fg = bg = ""
            for (j = i; j < i + piece; j++) printf "%s", glyph(r * w + j)
            print ""
        }
    ne = 0
}

# Keeps the character with the fewest wrong points: it covers n points, s of them in the shape.
# Its colours can also be the other way round.
function try(char, n, s,    wrong) {
    wrong = n - s + whole - s
    if (wrong < best) { best = wrong; best_char = char; ink = shape; paper = band }
    if (192 - wrong < best) { best = 192 - wrong; best_char = char; ink = band; paper = shape }
}
function glyph(cell,    k, q, m, s, text) {
    whole = total[cell] + 0
    best = 193
    try(" ", 0, 0)
    if (whole % 192) {
        # under[k, q]: points of the shape in column k, from row q down.
        for (k = 0; k < 8; k++) {
            under[k, 24] = 0
            for (q = 23; q >= 0; q--) under[k, q] = under[k, q + 1] + ((cell, k, q) in point)
        }
        for (m = 1; m <= nglyph; m++) {
            s = 0
            for (k = 0; k < 8; k++) s += under[k, from[m, k]] - under[k, to[m, k]]
            try(char[m], size[m], s)
        }
    }
    text = ""
    if (paper != bg) { text = "\\e[48;" paper "m"; bg = paper }
    if (best_char != " " && ink != fg) { text = text "\\e[38;" ink "m"; fg = ink }
    return text best_char
}

# A character: in column k of a cell it covers the rows from[k] to to[k].
function add(c) { char[++nglyph] = c; size[nglyph] = 0 }
function cover(k, a, b) { from[nglyph, k] = a; to[nglyph, k] = b; size[nglyph] += b - a }

BEGIN {
    n = split("▁ ▂ ▃ ▄ ▅ ▆ ▇", list, " ")
    for (i = 1; i <= n; i++) { add(list[i]); for (k = 0; k < 8; k++) cover(k, 24 - 3 * i, 24) }
    n = split("▏ ▎ ▍ ▌ ▋ ▊ ▉", list, " ")
    for (i = 1; i <= n; i++) { add(list[i]); for (k = 0; k < 8; k++) cover(k, 0, k < i ? 24 : 0) }
    # Quarters of a cell: the rows of the left half, then of the right half.
    n = split("▘ 0 12 0 0 ▝ 0 0 0 12 ▖ 12 24 0 0 ▗ 0 0 12 24 ▚ 0 12 12 24", list, " ")
    for (i = 1; i <= n; i += 5) {
        add(list[i])
        for (k = 0; k < 8; k++) cover(k, list[i + (k < 4 ? 1 : 3)], list[i + (k < 4 ? 2 : 4)])
    }
    # Cells filled below a line: its ends, across (0 to 8) and down (0 to 24).
    n = slant ? split("🬭 0 16 8 16 🬹 0 8 8 8 " \
        "🬼 0 16 4 24 🬽 0 16 8 24 🬾 0 8 4 24 🬿 0 8 8 24 " \
        "🭀 0 0 4 24 🭁 0 8 4 0 🭂 0 8 8 0 🭃 0 16 4 0 " \
        "🭄 0 16 8 0 🭅 0 24 4 0 🭆 0 16 8 8 🭇 4 24 8 16 " \
        "🭈 0 24 8 16 🭉 4 24 8 8 🭊 0 24 8 8 🭋 4 24 8 0 " \
        "🭌 4 0 8 8 🭍 0 0 8 8 🭎 4 0 8 16 🭏 0 0 8 16 " \
        "🭐 4 0 8 24 🭑 0 8 8 16 ◢ 0 24 8 0 ◣ 0 0 8 24", list, " ") : 0
    for (i = 1; i <= n; i += 5) {
        add(list[i])
        for (k = 0; k < 8; k++) {
            y = list[i+2] + (k + 0.5 - list[i+1]) * (list[i+4] - list[i+2]) / (list[i+3] - list[i+1])
            cover(k, y < 0 ? 0 : y > 24 ? 24 : int(y + 0.5), 24)
        }
    }

    # The contours of crates/brand-reveal/src/geometry.rs, checked by SSC34.
    word[1] = "M876 109.5H821.25C851.488 109.5 876 134.012 876 164.25C876 194.488 851.488 219 821.25 219H492.75C462.512 219 438 194.488 438 164.25V191.625C438 206.744 425.744 219 410.625 219H0V109.5H54.75V164.25H238.97C251.223 164.25 254.228 147.195 242.713 143.008L0 54.75V27.375C0 12.2562 12.2562 0 27.375 0H438V54.75C438 24.5124 462.512 0 492.75 0H821.25C851.488 0 876 24.5124 876 54.75Z"
    word[2] = "M821.25 164.25V82.125C821.25 67.0062 808.994 54.75 793.875 54.75H520.125C505.006 54.75 492.75 67.0062 492.75 82.125V109.5H383.25V54.75H199.03C186.778 54.7502 183.773 71.805 195.287 75.9924L438 164.25Z"
    word[3] = "M876 109.5H930.75C900.512 109.5 876 84.988 876 54.75C876 24.512 900.512 0 930.75 0H1259.25C1289.488 0 1314 24.512 1314 54.75V27.375C1314 12.256 1326.256 0 1341.375 0H1752V109.5H1697.25V54.75H1513.03C1500.777 54.75 1497.772 71.805 1509.287 75.992L1752 164.25V191.625C1752 206.7438 1739.7438 219 1724.625 219H1314V164.25C1314 194.4876 1289.488 219 1259.25 219H930.75C900.512 219 876 194.4876 876 164.25Z"
    word[4] = "M930.75 54.75V136.875C930.75 151.9938 943.006 164.25 958.125 164.25H1231.875C1246.994 164.25 1259.25 151.9938 1259.25 136.875V109.5H1368.75V164.25H1552.97C1565.222 164.2498 1568.227 147.195 1556.713 143.0076L1314 54.75Z"
    blade[1] = "M148 148V0C148 81.7381 214.262 148 296 148Z"
    blade[2] = "M148 148V296C148 214.262 81.7381 148 0 148Z"

    shape = pale
    co = 1; ne = si = cx = cy = ox = oy = 0; mx = rows * 8; my = rows / 2
    sx = rows * 16 / 1752; sy = rows / 219
    for (i = 1; i <= 4; i++) contour(word[i])
    fill(rows * 16, rows, rows)

    shape = pink
    cx = cy = 148; ox = mx = rows + 1; oy = my = (rows + 2) / 2
    sy = (rows + 1) / 296; sx = sy * 2
    split("1 0.70710678 0", cosine, " ")
    for (turn = 1; turn <= 3; turn++) {
        co = cosine[turn]; si = cosine[4 - turn]
        for (i = 1; i <= 2; i++) contour(blade[i])
        fill(2 * (rows + 1), rows + 2, 2 * (rows + 1))
    }
}
