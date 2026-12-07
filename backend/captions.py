"""Caption word-by-word sebagai file ASS (satu sumber untuk render).

Kata dikelompokkan per 1-3 kata. Kata yang sedang diucapkan diberi warna highlight.
"""
import re

DEFAULT_STYLE = {
    "font_family": "Arial",
    "font_size": 82,           # pada tinggi 1920; diskalakan ke resolusi output
    "color": "#FFFFFF",
    "highlight_color": "#FFD400",
    "outline_color": "#000000",
    "outline_px": 6,
    "bold": 1,
    "uppercase": 1,
    "words_per_line": 3,
    "position_y": 0.70,
    "animation": "none",
}


def ass_color(hex_):
    h = (hex_ or "").strip().lstrip("#")
    if len(h) == 3 and all(c in "0123456789abcdefABCDEF" for c in h):
        h = "".join(c * 2 for c in h)
    if len(h) != 6 or not all(c in "0123456789abcdefABCDEF" for c in h):
        h = "FFFFFF"
    r, g, b = h[0:2], h[2:4], h[4:6]
    return f"&H00{b}{g}{r}".upper()


def ass_time(t):
    t = max(0.0, t)
    cs = int(round(t * 100))
    return f"{cs // 360000}:{(cs // 6000) % 60:02d}:{(cs // 100) % 60:02d}.{cs % 100:02d}"


def srt_time(t):
    t = max(0.0, t)
    ms = int(round(t * 1000))
    return f"{ms // 3600000:02d}:{(ms // 60000) % 60:02d}:{(ms // 1000) % 60:02d},{ms % 1000:03d}"


def _iter_groups(words, segs, overrides, max_w):
    """Kelompokkan kata per frasa di sepanjang segmen output dengan timing sinkron."""
    offset = 0.0
    for seg_s, seg_e in segs:
        seg_dur = max(0.0, seg_e - seg_s)
        sel = []
        for idx, w in enumerate(words):
            if w["e"] <= seg_s or w["s"] >= seg_e:
                continue
            t = overrides.get(str(idx), w["t"])
            if not t.strip():
                continue
            sel.append({
                "t": t.strip(),
                "s": offset + (max(w["s"], seg_s) - seg_s),
                "e": offset + (min(w["e"], seg_e) - seg_s),
            })
        groups = group_words(sel, max_w)
        seg_end_out = offset + seg_dur
        for gi, g in enumerate(groups):
            g_end = g[-1]["e"]
            nxt_start = groups[gi + 1][0]["s"] if gi + 1 < len(groups) else seg_end_out
            hold = min(nxt_start, g_end + 0.4, seg_end_out)
            yield g, hold
        offset = seg_end_out


def clean(text):
    return text.replace("\\", "").replace("{", "(").replace("}", ")").replace("\n", " ")


def group_words(words, max_words):
    groups, cur = [], []
    for i, w in enumerate(words):
        cur.append(w)
        nxt = words[i + 1] if i + 1 < len(words) else None
        brk = (
            len(cur) >= max_words
            or re.search(r"[.,?!…;:]$", w["t"])
            or (nxt is not None and nxt["s"] - w["e"] > 0.5)
            or nxt is None
        )
        if brk:
            groups.append(cur)
            cur = []
    return groups


def build_ass(words, clip_start, clip_end, width, height, style=None, overrides=None, positions=None,
              subtitles=True, title=None, title_y=0.10, watermark_text="", watermark_pos="tr",
              watermark_opacity=0.85, segments=None, offset_s: float = 0.0, highlight_keywords=None):
    """words: transkrip penuh [{t,s,e}]. Kembalikan teks file ASS untuk satu klip.

    positions: [(s, e, y)] posisi vertikal caption (0..1) per rentang waktu klip.
    y=None berarti posisi bawaan gaya. e=0 di segmen terakhir = sampai akhir.
    title: judul hook yang tampil di 3 detik pertama (None = tidak ada).
    segments: daftar segmen sumber [(src_s, src_e), ...] untuk mode Hook 5 detik di depan.
    """
    st = {**DEFAULT_STYLE, **(style or {})}
    overrides = overrides or {}
    scale = height / 1920
    if width > height:  # landscape: caption relatif ke tinggi lebih kecil
        scale = height / 1080 * 0.75
    size = max(18, round(st["font_size"] * scale))
    outline = max(1, round(st["outline_px"] * scale))

    def y_at(t):
        yy = None
        for k, (ps, pe, py) in enumerate(positions or []):
            last = k == len(positions) - 1
            if ps <= t and (t < pe or last or pe <= ps):
                yy = py
                break
        return round(height * (yy if yy is not None else st["position_y"]))
    base, hi = ass_color(st["color"]), ass_color(st["highlight_color"])

    segs = list(segments) if segments else [(clip_start, clip_end)]
    total_dur = sum(max(0.0, e - s) for s, e in segs)

    font_fam = str(st.get("font_family") or "Poppins ExtraBold").replace(",", " ").replace("\n", " ").replace("\r", " ").strip() or "Poppins ExtraBold"
    if st.get("box"):
        # BorderStyle 3 = kotak solid; libass memakai OutlineColour sebagai warna kotak
        cap_style = (f"Style: Cap,{font_fam},{size},{base},{base},{ass_color(st['outline_color'])},"
                     f"&H00000000,{-1 if st['bold'] else 0},0,0,0,100,100,0,0,3,{outline},0,5,40,40,0,1\n")
    else:
        cap_style = (f"Style: Cap,{font_fam},{size},{base},{base},{ass_color(st['outline_color'])},"
                     f"&H80000000,{-1 if st['bold'] else 0},0,0,0,100,100,0,0,1,{outline},{max(1, outline // 2)},"
                     "5,40,40,0,1\n")
    tsize = max(16, round(76 * scale))
    title_style = (f"Style: Title,Poppins ExtraBold,{tsize},&H00111111,&H00111111,&H00FFFFFF,&H00000000,"
                   f"0,0,0,0,100,100,0,0,3,{max(2, round(16 * scale))},0,5,60,60,0,1\n")

    a = f"{round((1 - max(0.05, min(1.0, watermark_opacity))) * 255):02X}"
    wm_style = (f"Style: WM,Poppins SemiBold,{max(14, round(44 * scale))},&H{a}FFFFFF,&H{a}FFFFFF,&H{a}000000,"
                f"&H{a}000000,0,0,0,0,100,100,0,0,1,{max(1, round(3 * scale))},0,7,0,0,0,1\n")

    head = (
        "[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\nScaledBorderAndShadow: yes\n"
        f"PlayResX: {width}\nPlayResY: {height}\n\n"
        "[V4+ Styles]\n"
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
        "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, "
        "MarginR, MarginV, Encoding\n"
        + cap_style
        + title_style + wm_style + "\n"
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    )
    lines = []
    if title and title.strip():
        dur = min(3.0, total_dur)
        lines.append(f"Dialogue: 1,{ass_time(0)},{ass_time(dur)},Title,,0,0,0,,"
                     f"{{\\pos({width // 2},{round(height * title_y)})\\fad(150,250)\\q0}}{clean(title.strip())}")
    if watermark_text:
        m = round(width * 0.03)
        an = {"tl": 7, "tr": 9, "bl": 1, "br": 3}.get(watermark_pos, 9)
        x = m if an in (7, 1) else width - m
        y = m if an in (7, 9) else height - m
        lines.append(f"Dialogue: 2,{ass_time(0)},{ass_time(total_dur + 1)},WM,,0,0,0,,"
                     f"{{\\an{an}\\pos({x},{y})}}{clean(watermark_text)}")
    if subtitles:
        max_w = max(1, int(st["words_per_line"] or 3))
        anim = (st.get("animation") or "none").lower()
        kw = {k.strip().lower() for k in (highlight_keywords or []) if k and k.strip()} or None
        for g, hold in _iter_groups(words, segs, overrides, max_w):
            for wi, w in enumerate(g):
                s = max(0.0, w["s"] + offset_s)
                e = max(0.0, (g[wi + 1]["s"] if wi + 1 < len(g) else hold) + offset_s)
                if e <= s:
                    continue
                parts = []
                for k, x in enumerate(g):
                    raw_tok = x["t"].upper() if st["uppercase"] else x["t"]
                    txt = clean(raw_tok)
                    is_kw = bool(kw and raw_tok.strip(".,!?;:\"'").lower() in kw)
                    if k == wi:
                        if anim == "pop":
                            parts.append(f"{{\\c{hi}\\fscx116\\fscy116\\t(0,80,\\fscx100\\fscy100)}}{txt}{{\\c{base}\\fscx100\\fscy100}}")
                        elif anim == "bounce":
                            parts.append(f"{{\\c{hi}\\fscx85\\fscy85\\t(0,60,\\fscx114\\fscy114)\\t(60,130,\\fscx100\\fscy100)}}{txt}{{\\c{base}\\fscx100\\fscy100}}")
                        elif anim == "karaoke":
                            parts.append(f"{{\\c{hi}\\fscx110\\fscy110\\t(0,70,\\fscx100\\fscy100)}}{txt}{{\\c{base}\\fscx100\\fscy100}}")
                        else:
                            parts.append(f"{{\\c{hi}}}{txt}{{\\c{base}}}")
                    elif anim == "karaoke" and k < wi:
                        parts.append(f"{{\\c{hi}}}{txt}{{\\c{base}}}")
                    elif is_kw:
                        reset_b = "\\b1" if st.get("bold") else "\\b0"
                        parts.append(f"{{\\b1\\c{hi}}}{txt}{{{reset_b}\\c{base}}}")
                    else:
                        parts.append(txt)
                text = " ".join(parts)
                lines.append(f"Dialogue: 0,{ass_time(s)},{ass_time(e)},Cap,,0,0,0,,{{\\pos({width // 2},{y_at(s)})}}{text}")
    return head + "\n".join(lines) + "\n"


def vtt_time(t: float) -> str:
    """Format detik -> HH:MM:SS.mmm untuk WebVTT."""
    t = max(0.0, t)
    cs = round(t * 1000)
    h, r = divmod(cs, 3600000)
    m, r = divmod(r, 60000)
    s, ms = divmod(r, 1000)
    return f"{h:02d}:{m:02d}:{s:02d}.{ms:03d}"


def _format_cue_words(words_group, uppercase: bool, highlight_keywords: set[str] | None, tag: str | None) -> str:
    parts = []
    for w in words_group:
        tok = w["t"].upper() if uppercase else w["t"]
        if highlight_keywords and tok.strip(".,!?;:\"'").lower() in highlight_keywords and tag:
            tok = f"<{tag}>{tok}</{tag}>"
        parts.append(tok)
    return " ".join(parts).strip()


def build_srt(
    words,
    clip_start,
    clip_end,
    style=None,
    overrides=None,
    segments=None,
    offset_s: float = 0.0,
    highlight_keywords: list[str] | None = None,
) -> str:
    """Bangun file subtitle SubRip (.srt) standar yang sinkron dengan timeline output klip."""
    st = {**DEFAULT_STYLE, **(style or {})}
    overrides = overrides or {}
    segs = list(segments) if segments else [(clip_start, clip_end)]
    max_w = max(1, int(st["words_per_line"] or 3))
    kw = {k.strip().lower() for k in (highlight_keywords or []) if k and k.strip()} or None
    blocks = []
    idx = 1
    for g, hold in _iter_groups(words, segs, overrides, max_w):
        s = max(0.0, g[0]["s"] + offset_s)
        e = max(0.0, hold + offset_s)
        if e <= s:
            continue
        text = _format_cue_words(g, bool(st.get("uppercase")), kw, "b")
        if not text:
            continue
        blocks.append(f"{idx}\n{srt_time(s)} --> {srt_time(e)}\n{text}\n")
        idx += 1
    return "\n".join(blocks)


def build_vtt(
    words,
    clip_start,
    clip_end,
    style=None,
    overrides=None,
    segments=None,
    offset_s: float = 0.0,
    highlight_keywords: list[str] | None = None,
) -> str:
    """Bangun file subtitle WebVTT (.vtt) standar yang sinkron dengan timeline output klip."""
    st = {**DEFAULT_STYLE, **(style or {})}
    overrides = overrides or {}
    segs = list(segments) if segments else [(clip_start, clip_end)]
    max_w = max(1, int(st["words_per_line"] or 3))
    kw = {k.strip().lower() for k in (highlight_keywords or []) if k and k.strip()} or None
    blocks = ["WEBVTT", ""]
    for g, hold in _iter_groups(words, segs, overrides, max_w):
        s = max(0.0, g[0]["s"] + offset_s)
        e = max(0.0, hold + offset_s)
        if e <= s:
            continue
        text = _format_cue_words(g, bool(st.get("uppercase")), kw, "b")
        if not text:
            continue
        blocks.append(f"{vtt_time(s)} --> {vtt_time(e)}\n{text}\n")
    return "\n".join(blocks)
