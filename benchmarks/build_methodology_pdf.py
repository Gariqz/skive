#!/usr/bin/env python3
"""Generate the monochrome Times New Roman Skive v0.4.0 benchmark technical report PDF.

Reads benchmarks/results-windows-x64.json (required) and optionally
benchmarks/results-macos-arm64.json (auto-detected when present, or passed via
--macos-json). Outputs a US Letter publication-grade black-and-white PDF using
embedded Times New Roman and Courier New fonts, academic booktabs tables, and
pure-vector monochrome charts.
"""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import math
import sys
from pathlib import Path
from typing import Any, Sequence

from reportlab.lib import colors
from reportlab.lib.enums import TA_CENTER, TA_JUSTIFY, TA_LEFT, TA_RIGHT
from reportlab.lib.pagesizes import letter
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import inch
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.pdfmetrics import registerFontFamily
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas
from reportlab.platypus import (
    BaseDocTemplate,
    Flowable,
    Frame,
    KeepTogether,
    PageBreak,
    PageTemplate,
    Paragraph,
    Spacer,
    Table,
    TableStyle,
)

# ---------------------------------------------------------------------------
# Strict Monochrome Palette (R == G == B on every entry)
# ---------------------------------------------------------------------------
HEX_BLACK = "#000000"
HEX_NEAR_BLACK = "#1A1A1A"
HEX_CHARCOAL = "#333333"
HEX_DARK_GRAY = "#4D4D4D"
HEX_MID_GRAY = "#666666"
HEX_GRAY = "#8C8C8C"
HEX_LIGHT_GRAY = "#B3B3B3"
HEX_RULE_GRAY = "#D9D9D9"
HEX_SOFT_GRAY = "#E6E6E6"
HEX_TINT = "#F2F2F2"
HEX_WHITE = "#FFFFFF"

BLACK = colors.HexColor(HEX_BLACK)
NEAR_BLACK = colors.HexColor(HEX_NEAR_BLACK)
CHARCOAL = colors.HexColor(HEX_CHARCOAL)
DARK_GRAY = colors.HexColor(HEX_DARK_GRAY)
MID_GRAY = colors.HexColor(HEX_MID_GRAY)
GRAY = colors.HexColor(HEX_GRAY)
LIGHT_GRAY = colors.HexColor(HEX_LIGHT_GRAY)
RULE_GRAY = colors.HexColor(HEX_RULE_GRAY)
SOFT_GRAY = colors.HexColor(HEX_SOFT_GRAY)
TINT = colors.HexColor(HEX_TINT)
WHITE = colors.HexColor(HEX_WHITE)

# ---------------------------------------------------------------------------
# Page Geometry (US Letter, 1.0 in L/R, 0.95 in T/B)
# ---------------------------------------------------------------------------
PAGE_W, PAGE_H = letter  # 612 x 792 pt
MARGIN_L = 1.0 * inch    # 72.0 pt
MARGIN_R = 1.0 * inch    # 72.0 pt
MARGIN_T = 0.95 * inch   # 68.4 pt
MARGIN_B = 0.95 * inch   # 68.4 pt
BODY_W = PAGE_W - MARGIN_L - MARGIN_R  # 468.0 pt
BODY_H = PAGE_H - MARGIN_T - MARGIN_B  # 655.2 pt

REPORT_ID = "SKV-TR-2026-04"
REPORT_HEADER_LEFT = "Skive v0.4.0 \u2014 Cross-Platform Hardware Footprint & Telemetry Study"
REPORT_HEADER_RIGHT = f"Technical Report \u00b7 {REPORT_ID}"
REPORT_FOOTER_LEFT = "github.com/Gariqz/skive \u00b7 Reproducible Artifact Study"

# Prior v0.3.0 Direct2D/WARP baseline (formerly Brim) documented in README.md
V030_BASELINE = {
    "priv_ws_mb": 10.52,
    "priv_commit_mb": 19.37,
    "threads": 17,
    "startup_cpu_ms": 500.0,
    "download_mb": 2.60,
    "installed_mb": 5.38,
    "ico_kb_before": 85.3,
    "ico_kb_after": 10.3,
}

# Screening exclusions documented in benchmarks/METHODOLOGY.md
STATIC_WIN_EXCLUSIONS = [
    (
        "wojtekmaj/ai-usage",
        "Exited during launch (exit code -1073741189) before completing the 15 s warmup window.",
    ),
    (
        "ap08960695/ai-usage-tracker",
        "Electron renderer process remained deferred inside the unauthenticated headless sandbox.",
    ),
]

# Prior Windows screening note versions for macOS-only utilities (METHODOLOGY.md)
PRIOR_MACOS_SCREENING_NOTES = {
    "steipete/CodexBar": ("v0.86.0", "85.69 MiB"),
    "robinebers/openusage": ("v0.8.1", "19.25 MiB"),
    "hamed-elfayome/Claude-Usage-Tracker": ("v3.4.0", "8.93 MiB"),
    "burakgon/ai-usage-menubar": ("v0.6.0", "4.45 MiB"),
}

# Isolated environment variables set per trial in benchmarks/bench-windows.ps1
WINDOWS_ISOLATED_ENV = [
    ("USERPROFILE", "Isolated user profile root (<profile>/up)"),
    ("APPDATA", "Roaming application data (<profile>/ad)"),
    ("LOCALAPPDATA", "Local application data (<profile>/la)"),
    ("HOME", "POSIX-style home directory override (<profile>/up)"),
    ("XDG_CONFIG_HOME", "XDG configuration store (<profile>/xdg)"),
    ("XDG_DATA_HOME", "XDG persistent data store (<profile>/xdgd)"),
    ("WEBVIEW2_USER_DATA_FOLDER", "Detached WebView2 browser profile (<profile>/wv2)"),
    ("SKIVE_DATA_DIR", "Skive ledger, config, and vault path (<profile>/skive)"),
    ("DOTNET_BUNDLE_EXTRACT_BASE_DIR", ".NET single-file extraction target (<profile>/dn)"),
    ("TEMP", "Primary temporary directory (<profile>/tmp)"),
    ("TMP", "Secondary temporary directory (<profile>/tmp)"),
]

# macOS isolated environment variables set per trial in benchmarks/bench-macos.sh
MACOS_ISOLATED_ENV = [
    ("HOME", "Isolated per-run home root (<profile>)"),
    ("CFFIXED_USER_HOME", "CoreFoundation user home override (<profile>)"),
    ("XDG_CONFIG_HOME", "XDG configuration store (<profile>/config)"),
    ("XDG_DATA_HOME", "XDG persistent data store (<profile>/data)"),
    ("XDG_CACHE_HOME", "XDG cache directory (<profile>/cache)"),
    ("SKIVE_DATA_DIR", "Skive ledger, config, and vault path (<profile>/skive)"),
    ("TMPDIR", "POSIX temporary directory (<profile>/tmp)"),
    ("SKIVE_BENCH_NO_PROMPTS", "Set to 1 to suppress interactive onboarding dialogs"),
    ("SKIVE_BENCH_EXPAND", "Set to 1 for expanded panel trial; unset for collapsed"),
]

# Short labels for charts
SHORT_LABELS = {
    "skive-collapsed": "Skive (Collapsed)",
    "skive-expanded": "Skive (Expanded)",
    "quota-usage-monitor": "Quota Usage Monitor",
    "claude-account-switcher": "Claude Acct Switcher",
    "codexbar-windows": "CodexBar for Win",
    "costats": "Costats",
    "win-codexbar": "Win-CodexBar",
    "skive-macos-collapsed": "Skive macOS (Coll.)",
    "skive-macos-expanded": "Skive macOS (Exp.)",
    "ai-usage-menubar": "AI Usage Menubar",
    "claude-usage-tracker": "Claude Usage Tracker",
    "openusage": "OpenUsage",
    "codexbar-macos": "CodexBar (macOS)",
}

WINDOWS_FONT_FILES = {
    "TimesNewRoman": "times.ttf",
    "TimesNewRoman-Bold": "timesbd.ttf",
    "TimesNewRoman-Italic": "timesi.ttf",
    "TimesNewRoman-BoldItalic": "timesbi.ttf",
    "CourierNew": "cour.ttf",
    "CourierNew-Bold": "courbd.ttf",
}


# ---------------------------------------------------------------------------
# Font Registration & Helpers
# ---------------------------------------------------------------------------
def register_fonts() -> None:
    font_dir = Path("C:/Windows/Fonts")
    missing = []
    for name, fname in WINDOWS_FONT_FILES.items():
        path = font_dir / fname
        if not path.is_file():
            missing.append(str(path))
            continue
        pdfmetrics.registerFont(TTFont(name, str(path)))
    if missing:
        raise FileNotFoundError(
            "Required TrueType fonts were not found: " + ", ".join(missing)
        )
    registerFontFamily(
        "TimesNewRoman",
        normal="TimesNewRoman",
        bold="TimesNewRoman-Bold",
        italic="TimesNewRoman-Italic",
        boldItalic="TimesNewRoman-BoldItalic",
    )
    registerFontFamily(
        "CourierNew",
        normal="CourierNew",
        bold="CourierNew-Bold",
        italic="CourierNew",
        boldItalic="CourierNew-Bold",
    )


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def esc(text: Any) -> str:
    return html.escape(str(text), quote=False)


def fmt_int(n: Any) -> str:
    return f"{int(round(float(n))):,}"


def fmt_mib(val: Any, decimals: int = 3) -> str:
    return f"{float(val):,.{decimals}f}"


def fmt_ms(val: Any, decimals: int = 1) -> str:
    return f"{float(val):,.{decimals}f}"


def fmt_pct(val: Any, decimals: int = 3) -> str:
    return f"{float(val):.{decimals}f}%"


def fmt_sha_wrapped(digest: str, chunk: int = 32) -> str:
    d = str(digest).strip().lower()
    if len(d) <= chunk:
        return esc(d)
    lines = [esc(d[i : i + chunk]) for i in range(0, len(d), chunk)]
    return "<br/>".join(lines)


def short_name(target: dict[str, Any]) -> str:
    slug = target.get("slug", "")
    return SHORT_LABELS.get(slug, target.get("name", slug))


def clean_stack_display(stack: str) -> str:
    return str(stack).replace(" (Zero-WARP)", " (Zero-WARP)")


def pct_delta(old: float, new: float) -> float:
    return ((new - old) / old) * 100.0 if old else 0.0


def build_styles() -> dict[str, ParagraphStyle]:
    return {
        "report_label": ParagraphStyle(
            "report_label",
            fontName="TimesNewRoman",
            fontSize=8.5,
            leading=11.0,
            textColor=DARK_GRAY,
            alignment=TA_LEFT,
            spaceAfter=4,
        ),
        "title": ParagraphStyle(
            "title",
            fontName="TimesNewRoman-Bold",
            fontSize=18.0,
            leading=22.0,
            textColor=BLACK,
            alignment=TA_LEFT,
            spaceBefore=6,
            spaceAfter=4,
        ),
        "subtitle": ParagraphStyle(
            "subtitle",
            fontName="TimesNewRoman-Italic",
            fontSize=10.5,
            leading=14.0,
            textColor=CHARCOAL,
            alignment=TA_LEFT,
            spaceAfter=10,
        ),
        "h1": ParagraphStyle(
            "h1",
            fontName="TimesNewRoman-Bold",
            fontSize=13.0,
            leading=16.0,
            textColor=BLACK,
            alignment=TA_LEFT,
            spaceBefore=16,
            spaceAfter=6,
            keepWithNext=True,
        ),
        "h2": ParagraphStyle(
            "h2",
            fontName="TimesNewRoman-Bold",
            fontSize=11.0,
            leading=14.0,
            textColor=BLACK,
            alignment=TA_LEFT,
            spaceBefore=11,
            spaceAfter=4,
            keepWithNext=True,
        ),
        "h3": ParagraphStyle(
            "h3",
            fontName="TimesNewRoman-BoldItalic",
            fontSize=10.5,
            leading=13.5,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
            spaceBefore=8,
            spaceAfter=3,
            keepWithNext=True,
        ),
        "body": ParagraphStyle(
            "body",
            fontName="TimesNewRoman",
            fontSize=10.5,
            leading=14.5,
            textColor=NEAR_BLACK,
            alignment=TA_JUSTIFY,
            spaceAfter=6,
        ),
        "body_tight": ParagraphStyle(
            "body_tight",
            fontName="TimesNewRoman",
            fontSize=9.5,
            leading=13.0,
            textColor=NEAR_BLACK,
            alignment=TA_JUSTIFY,
            spaceAfter=4,
        ),
        "abstract_body": ParagraphStyle(
            "abstract_body",
            fontName="TimesNewRoman",
            fontSize=9.5,
            leading=13.2,
            textColor=NEAR_BLACK,
            alignment=TA_JUSTIFY,
            spaceAfter=0,
        ),
        "bullet": ParagraphStyle(
            "bullet",
            fontName="TimesNewRoman",
            fontSize=10.5,
            leading=14.2,
            textColor=NEAR_BLACK,
            alignment=TA_JUSTIFY,
            leftIndent=16,
            firstLineIndent=-9,
            spaceAfter=4,
        ),
        "rq_item": ParagraphStyle(
            "rq_item",
            fontName="TimesNewRoman",
            fontSize=10.0,
            leading=13.8,
            textColor=NEAR_BLACK,
            alignment=TA_JUSTIFY,
            leftIndent=26,
            firstLineIndent=-26,
            spaceAfter=3.5,
        ),
        "code": ParagraphStyle(
            "code",
            fontName="CourierNew",
            fontSize=7.7,
            leading=10.6,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
        ),
        "table_caption": ParagraphStyle(
            "table_caption",
            fontName="TimesNewRoman",
            fontSize=8.7,
            leading=11.5,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
            spaceBefore=8,
            spaceAfter=3,
            keepWithNext=True,
        ),
        "fig_caption": ParagraphStyle(
            "fig_caption",
            fontName="TimesNewRoman",
            fontSize=8.5,
            leading=11.3,
            textColor=CHARCOAL,
            alignment=TA_JUSTIFY,
            spaceBefore=4,
            spaceAfter=9,
        ),
        "note": ParagraphStyle(
            "note",
            fontName="TimesNewRoman-Italic",
            fontSize=8.3,
            leading=10.8,
            textColor=DARK_GRAY,
            alignment=TA_LEFT,
            spaceBefore=3,
            spaceAfter=6,
        ),
        "th_l": ParagraphStyle(
            "th_l",
            fontName="TimesNewRoman-Bold",
            fontSize=7.9,
            leading=9.8,
            textColor=BLACK,
            alignment=TA_LEFT,
        ),
        "th_r": ParagraphStyle(
            "th_r",
            fontName="TimesNewRoman-Bold",
            fontSize=7.9,
            leading=9.8,
            textColor=BLACK,
            alignment=TA_RIGHT,
        ),
        "th_c": ParagraphStyle(
            "th_c",
            fontName="TimesNewRoman-Bold",
            fontSize=7.9,
            leading=9.8,
            textColor=BLACK,
            alignment=TA_CENTER,
        ),
        "td_l": ParagraphStyle(
            "td_l",
            fontName="TimesNewRoman",
            fontSize=7.8,
            leading=9.8,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
        ),
        "td_l_b": ParagraphStyle(
            "td_l_b",
            fontName="TimesNewRoman-Bold",
            fontSize=7.8,
            leading=9.8,
            textColor=BLACK,
            alignment=TA_LEFT,
        ),
        "td_r": ParagraphStyle(
            "td_r",
            fontName="TimesNewRoman",
            fontSize=7.8,
            leading=9.8,
            textColor=NEAR_BLACK,
            alignment=TA_RIGHT,
        ),
        "td_r_b": ParagraphStyle(
            "td_r_b",
            fontName="TimesNewRoman-Bold",
            fontSize=7.8,
            leading=9.8,
            textColor=BLACK,
            alignment=TA_RIGHT,
        ),
        "td_c": ParagraphStyle(
            "td_c",
            fontName="TimesNewRoman",
            fontSize=7.8,
            leading=9.8,
            textColor=NEAR_BLACK,
            alignment=TA_CENTER,
        ),
        "td_mono": ParagraphStyle(
            "td_mono",
            fontName="CourierNew",
            fontSize=6.7,
            leading=8.5,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
        ),
        "td_mono_s": ParagraphStyle(
            "td_mono_s",
            fontName="CourierNew",
            fontSize=7.2,
            leading=9.2,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
        ),
        "meta_k": ParagraphStyle(
            "meta_k",
            fontName="TimesNewRoman-Bold",
            fontSize=8.0,
            leading=10.3,
            textColor=DARK_GRAY,
            alignment=TA_LEFT,
        ),
        "meta_v": ParagraphStyle(
            "meta_v",
            fontName="TimesNewRoman",
            fontSize=8.2,
            leading=10.5,
            textColor=BLACK,
            alignment=TA_LEFT,
        ),
        "ref_item": ParagraphStyle(
            "ref_item",
            fontName="TimesNewRoman",
            fontSize=7.2,
            leading=8.6,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
            leftIndent=16,
            firstLineIndent=-16,
            spaceAfter=1.2,
        ),
        "app_td_l": ParagraphStyle(
            "app_td_l",
            fontName="TimesNewRoman",
            fontSize=6.6,
            leading=7.8,
            textColor=NEAR_BLACK,
            alignment=TA_LEFT,
        ),
        "app_td_l_b": ParagraphStyle(
            "app_td_l_b",
            fontName="TimesNewRoman-Bold",
            fontSize=6.6,
            leading=7.8,
            textColor=BLACK,
            alignment=TA_LEFT,
        ),
        "app_td_r": ParagraphStyle(
            "app_td_r",
            fontName="TimesNewRoman",
            fontSize=6.6,
            leading=7.8,
            textColor=NEAR_BLACK,
            alignment=TA_RIGHT,
        ),
        "app_td_r_b": ParagraphStyle(
            "app_td_r_b",
            fontName="TimesNewRoman-Bold",
            fontSize=6.6,
            leading=7.8,
            textColor=BLACK,
            alignment=TA_RIGHT,
        ),
        "app_th_l": ParagraphStyle(
            "app_th_l",
            fontName="TimesNewRoman-Bold",
            fontSize=6.9,
            leading=8.1,
            textColor=BLACK,
            alignment=TA_LEFT,
        ),
        "app_th_r": ParagraphStyle(
            "app_th_r",
            fontName="TimesNewRoman-Bold",
            fontSize=6.9,
            leading=8.1,
            textColor=BLACK,
            alignment=TA_RIGHT,
        ),
    }


# ---------------------------------------------------------------------------
# Custom Flowables & Two-Pass Canvas
# ---------------------------------------------------------------------------
class HorizontalRule(Flowable):
    def __init__(self, width: float = BODY_W, thickness: float = 0.5, color=BLACK, space_before: float = 0, space_after: float = 0):
        super().__init__()
        self.rule_width = width
        self.thickness = thickness
        self.color = color
        self.spaceBefore = space_before
        self.spaceAfter = space_after
        self.width = width
        self.height = thickness

    def draw(self) -> None:
        self.canv.saveState()
        self.canv.setStrokeColor(self.color)
        self.canv.setLineWidth(self.thickness)
        self.canv.line(0, 0, self.rule_width, 0)
        self.canv.restoreState()


class SectionHeading(Flowable):
    """H1 heading with thin 0.5 pt bottom hairline rule and PDF bookmark metadata."""

    def __init__(self, text: str, bookmark_key: str, style: ParagraphStyle, level: int = 0):
        super().__init__()
        self.text = text
        self.bookmark_key = bookmark_key
        self.level = level
        self.para = Paragraph(esc(text), style)
        self.spaceBefore = style.spaceBefore
        self.spaceAfter = style.spaceAfter
        self.keepWithNext = True
        self._w = BODY_W
        self._ph = 0.0

    def wrap(self, availWidth: float, availHeight: float):
        self._w = availWidth
        _, self._ph = self.para.wrap(availWidth, availHeight)
        self.width = availWidth
        self.height = self._ph + 3.0
        return (self.width, self.height)

    def draw(self) -> None:
        self.para.drawOn(self.canv, 0, 3.0)
        self.canv.saveState()
        self.canv.setStrokeColor(BLACK)
        self.canv.setLineWidth(0.5)
        self.canv.line(0, 0, self._w, 0)
        self.canv.restoreState()


class BookmarkMarker(Flowable):
    """Zero-height marker used by afterFlowable for H2 bookmarks."""

    def __init__(self, text: str, bookmark_key: str, level: int = 1):
        super().__init__()
        self.text = text
        self.bookmark_key = bookmark_key
        self.level = level
        self.width = 0
        self.height = 0
        self.keepWithNext = True

    def wrap(self, availWidth: float, availHeight: float):
        return (0, 0)

    def draw(self) -> None:
        pass


class ReportDocTemplate(BaseDocTemplate):
    def __init__(self, filename: str, **kwargs):
        super().__init__(filename, **kwargs)
        frame = Frame(
            MARGIN_L,
            MARGIN_B,
            BODY_W,
            BODY_H,
            leftPadding=0,
            rightPadding=0,
            topPadding=0,
            bottomPadding=0,
            id="body",
        )
        self.addPageTemplates([PageTemplate(id="main", frames=[frame])])

    def afterFlowable(self, flowable) -> None:
        if isinstance(flowable, (SectionHeading, BookmarkMarker)):
            self.canv.bookmarkPage(flowable.bookmark_key)
            self.canv.addOutlineEntry(
                flowable.text,
                flowable.bookmark_key,
                level=flowable.level,
                closed=False,
            )


class NumberedCanvas(canvas.Canvas):
    """Two-pass canvas adding headers (pages 2..N) and 'Page X of N' footers."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self._saved_page_states: list[dict[str, Any]] = []

    def showPage(self) -> None:
        self._saved_page_states.append(dict(self.__dict__))
        self._startPage()

    def save(self) -> None:
        total_pages = len(self._saved_page_states)
        for state in self._saved_page_states:
            self.__dict__.update(state)
            self._draw_chrome(total_pages)
            super().showPage()
        super().save()

    def _draw_chrome(self, total_pages: int) -> None:
        page_num = self._pageNumber
        self.saveState()

        # Running header on pages 2..N only
        if page_num > 1:
            hy_text = PAGE_H - 44.0
            hy_rule = PAGE_H - 49.0
            self.setStrokeColor(BLACK)
            self.setLineWidth(0.5)
            self.line(MARGIN_L, hy_rule, PAGE_W - MARGIN_R, hy_rule)

            self.setFillColor(CHARCOAL)
            self.setFont("TimesNewRoman-Italic", 8.5)
            self.drawString(MARGIN_L, hy_text, REPORT_HEADER_LEFT)

            self.setFillColor(DARK_GRAY)
            self.setFont("TimesNewRoman", 8.5)
            self.drawRightString(PAGE_W - MARGIN_R, hy_text, REPORT_HEADER_RIGHT)

        # Running footer on every page (including page 1)
        fy_rule = 51.0
        fy_text = 39.0
        self.setStrokeColor(BLACK)
        self.setLineWidth(0.5)
        self.line(MARGIN_L, fy_rule, PAGE_W - MARGIN_R, fy_rule)

        self.setFillColor(DARK_GRAY)
        self.setFont("TimesNewRoman", 8.2)
        self.drawString(MARGIN_L, fy_text, REPORT_FOOTER_LEFT)
        self.drawRightString(PAGE_W - MARGIN_R, fy_text, f"Page {page_num} of {total_pages}")

        self.restoreState()


# ---------------------------------------------------------------------------
# Pure-Vector Monochrome Drawing Helpers
# ---------------------------------------------------------------------------
def draw_hatched_rect(
    c: canvas.Canvas,
    x: float,
    y: float,
    w: float,
    h: float,
    fill_color=SOFT_GRAY,
    hatch_color=DARK_GRAY,
    border_color=NEAR_BLACK,
    spacing: float = 3.6,
    hatch_width: float = 0.4,
    border_width: float = 0.55,
) -> None:
    if w <= 0 or h <= 0:
        return
    c.saveState()
    c.setFillColor(fill_color)
    c.rect(x, y, w, h, stroke=0, fill=1)

    p = c.beginPath()
    p.rect(x, y, w, h)
    c.clipPath(p, stroke=0, fill=0)

    c.setStrokeColor(hatch_color)
    c.setLineWidth(hatch_width)
    offset = -h
    while offset < w + h:
        c.line(x + offset, y, x + offset + h, y + h)
        offset += spacing
    c.restoreState()

    c.saveState()
    c.setStrokeColor(border_color)
    c.setLineWidth(border_width)
    c.rect(x, y, w, h, stroke=1, fill=0)
    c.restoreState()


def draw_whisker(
    c: canvas.Canvas,
    x_start: float,
    x_end: float,
    y_mid: float,
    color=BLACK,
    line_width: float = 0.65,
    cap_half_h: float = 2.1,
) -> None:
    if x_end <= x_start + 0.25:
        return
    c.saveState()
    c.setStrokeColor(color)
    c.setLineWidth(line_width)
    c.line(x_start, y_mid, x_end, y_mid)
    c.line(x_end, y_mid - cap_half_h, x_end, y_mid + cap_half_h)
    c.restoreState()


def nice_ticks(max_val: float, count: int = 5) -> list[float]:
    if max_val <= 0:
        return [0.0, 1.0]
    raw_step = max_val / count
    mag = 10.0 ** math.floor(math.log10(raw_step))
    norm = raw_step / mag
    if norm <= 1.0:
        step = 1.0 * mag
    elif norm <= 2.0:
        step = 2.0 * mag
    elif norm <= 2.5:
        step = 2.5 * mag
    elif norm <= 5.0:
        step = 5.0 * mag
    else:
        step = 10.0 * mag
    ticks = []
    v = 0.0
    while v <= max_val + step * 1e-6:
        ticks.append(round(v, 6))
        v += step
    if ticks[-1] < max_val:
        ticks.append(round(ticks[-1] + step, 6))
    return ticks


# ---------------------------------------------------------------------------
# Vector Diagram & Chart Flowables
# ---------------------------------------------------------------------------
class ProtocolTimelineDiagram(Flowable):
    """Pure-vector monochrome diagram of the single-run 77-second cold-idle protocol."""

    def __init__(self, warmup_s: int = 15, sample_s: int = 60, interval_ms: int = 500, cooldown_s: int = 2):
        super().__init__()
        self.warmup_s = warmup_s
        self.sample_s = sample_s
        self.interval_ms = interval_ms
        self.cooldown_s = cooldown_s
        self.width = BODY_W
        self.height = 86.0

    def draw(self) -> None:
        c = self.canv
        c.saveState()

        # Subtle frame box
        c.setFillColor(WHITE)
        c.setStrokeColor(RULE_GRAY)
        c.setLineWidth(0.5)
        c.rect(0, 0, self.width, self.height, stroke=1, fill=1)

        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 8.2)
        c.drawString(10, self.height - 13, "Single-Trial Execution Timeline (Serial Cold-Idle Protocol, 3 Runs per Target)")

        pad_l = 12.0
        pad_r = 12.0
        bar_w = self.width - pad_l - pad_r
        bar_y = 33.0
        bar_h = 24.0

        # Proportional visual widths (slightly expanded cooldown for legibility)
        w_warm = bar_w * 0.28
        w_steady = bar_w * 0.56
        w_cool = bar_w - w_warm - w_steady

        # Warmup block
        draw_hatched_rect(c, pad_l, bar_y, w_warm, bar_h, fill_color=TINT, hatch_color=LIGHT_GRAY, border_color=BLACK, spacing=4.5)
        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 7.6)
        c.drawCentredString(pad_l + w_warm / 2, bar_y + 13.5, f"Warmup ({self.warmup_s} s @ {self.interval_ms} ms)")
        c.setFont("TimesNewRoman", 6.8)
        c.drawCentredString(pad_l + w_warm / 2, bar_y + 5.0, "Peak CPU tracking (startup_cpu_ms)")

        # Steady-state block
        xs = pad_l + w_warm
        c.setFillColor(BLACK)
        c.rect(xs, bar_y, w_steady, bar_h, stroke=1, fill=1)
        c.setFillColor(WHITE)
        c.setFont("TimesNewRoman-Bold", 7.6)
        c.drawCentredString(xs + w_steady / 2, bar_y + 13.5, f"Steady-State Sampling ({self.sample_s} s @ {self.interval_ms} ms)")
        c.setFont("TimesNewRoman", 6.8)
        c.drawCentredString(xs + w_steady / 2, bar_y + 5.0, "~118 samples/run \u00b7 Full recursive process tree")

        # Teardown/cooldown block
        xc = xs + w_steady
        c.setFillColor(SOFT_GRAY)
        c.setStrokeColor(BLACK)
        c.setLineWidth(0.6)
        c.rect(xc, bar_y, w_cool, bar_h, stroke=1, fill=1)
        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 7.1)
        c.drawCentredString(xc + w_cool / 2, bar_y + 13.5, f"Teardown ({self.cooldown_s} s)")
        c.setFont("TimesNewRoman", 6.4)
        c.drawCentredString(xc + w_cool / 2, bar_y + 5.0, "Kill tree + wipe")

        # Event ticks below bar (t = 3.5 s uses leader offset to prevent label collision)
        t0_x = pad_l
        t35_x = pad_l + w_warm * (3.5 / max(1, self.warmup_s))
        t35_lbl_x = pad_l + w_warm * 0.56
        c.setStrokeColor(BLACK)
        c.setLineWidth(0.6)

        # t = 0 s (left-aligned)
        c.line(t0_x, bar_y - 3.5, t0_x, bar_y)
        c.setFillColor(BLACK)
        c.setFont("CourierNew-Bold", 6.2)
        c.drawString(t0_x, 20.5, "t = 0 s")
        c.setFont("TimesNewRoman", 6.3)
        c.setFillColor(DARK_GRAY)
        c.drawString(t0_x, 12.0, "Launch")

        # t = 3.5 s (vertical dashed line inside warmup bar + diagonal leader)
        c.saveState()
        c.setStrokeColor(CHARCOAL)
        c.setLineWidth(0.55)
        c.setDash([1.5, 1.5])
        c.line(t35_x, bar_y, t35_x, bar_y + bar_h)
        c.restoreState()
        c.line(t35_x, bar_y, t35_x, bar_y - 3.0)
        c.line(t35_x, bar_y - 3.0, t35_lbl_x, bar_y - 6.5)
        c.setFillColor(BLACK)
        c.setFont("CourierNew-Bold", 6.2)
        c.drawCentredString(t35_lbl_x, 20.5, "t = 3.5 s")
        c.setFont("TimesNewRoman", 6.3)
        c.setFillColor(DARK_GRAY)
        c.drawCentredString(t35_lbl_x, 12.0, "State check")

        # t = 15 s, 75 s, 77 s
        for mx, t_lbl, desc, align in [
            (xs, f"t = {self.warmup_s} s", "cpuBaseline", TA_CENTER),
            (xc, f"t = {self.warmup_s + self.sample_s} s", "cpuSteadyMax", TA_CENTER),
            (pad_l + bar_w, f"t = {self.warmup_s + self.sample_s + self.cooldown_s} s", "Clean", TA_RIGHT),
        ]:
            c.line(mx, bar_y - 3.5, mx, bar_y)
            c.setFillColor(BLACK)
            c.setFont("CourierNew-Bold", 6.2)
            if align == TA_RIGHT:
                c.drawRightString(mx, 20.5, t_lbl)
                c.setFont("TimesNewRoman", 6.3)
                c.setFillColor(DARK_GRAY)
                c.drawRightString(mx, 12.0, desc)
            else:
                c.drawCentredString(mx, 20.5, t_lbl)
                c.setFont("TimesNewRoman", 6.3)
                c.setFillColor(DARK_GRAY)
                c.drawCentredString(mx, 12.0, desc)

        c.restoreState()


class MemoryComparisonChart(Flowable):
    """Grouped horizontal bar chart for Memory (primary + commit) with P95 whiskers + zoomed inset.

    Works for both Windows (priv_ws_mb + priv_commit_mb) and macOS (phys_footprint_mb + rss_mb).
    """

    def __init__(
        self,
        targets: Sequence[dict[str, Any]],
        primary_key: str,
        secondary_key: str,
        primary_label: str,
        secondary_label: str,
        inset_cutoff_mb: float = 3.5,
        title_main: str = "",
        title_inset: str = "",
        right_header: str = "Top: WS / Bot: Commit (MiB)",
    ):
        super().__init__()
        self.targets = sorted(targets, key=lambda t: float(t["summary"][primary_key]["median"]))
        self.primary_key = primary_key
        self.secondary_key = secondary_key
        self.primary_label = primary_label
        self.secondary_label = secondary_label
        self.inset_cutoff_mb = inset_cutoff_mb
        self.title_main = title_main
        self.title_inset = title_inset
        self.right_header = right_header
        self.inset_targets = [
            t for t in self.targets if float(t["summary"][primary_key]["p95"]) <= inset_cutoff_mb * 1.15
        ]
        self.width = BODY_W
        self.row_h_main = 16.5
        self.row_h_inset = 12.2
        self.main_h = 19.0 + len(self.targets) * self.row_h_main + 21.0
        self.inset_h = (19.0 + len(self.inset_targets) * self.row_h_inset + 17.0) if self.inset_targets else 0.0
        self.gap_h = 6.0 if self.inset_targets else 0.0
        self.height = 15.0 + self.main_h + self.gap_h + self.inset_h

    def draw(self) -> None:
        c = self.canv
        c.saveState()

        # Subtle outer framing line (top/bottom hairline keeps academic look)
        c.setStrokeColor(RULE_GRAY)
        c.setLineWidth(0.5)
        c.rect(0, 0, self.width, self.height, stroke=1, fill=0)

        # Legend row across the top
        ly = self.height - 12.5
        lx = 10.0
        c.setFillColor(BLACK)
        c.rect(lx, ly - 0.5, 9.0, 6.5, stroke=0, fill=1)
        c.setFont("TimesNewRoman", 7.1)
        c.drawString(lx + 12.0, ly, f"Skive {self.primary_label}")

        lx += 110.0
        c.setFillColor(MID_GRAY)
        c.rect(lx, ly - 0.5, 9.0, 6.5, stroke=0, fill=1)
        c.setFillColor(NEAR_BLACK)
        c.drawString(lx + 12.0, ly, f"Peer {self.primary_label}")

        lx += 108.0
        draw_hatched_rect(c, lx, ly - 0.5, 9.0, 6.5, fill_color=SOFT_GRAY, hatch_color=DARK_GRAY, border_color=NEAR_BLACK, spacing=2.8, hatch_width=0.35, border_width=0.5)
        c.setFillColor(NEAR_BLACK)
        c.drawString(lx + 12.0, ly, f"{self.secondary_label}")

        lx += 96.0
        c.setStrokeColor(BLACK)
        c.setLineWidth(0.75)
        c.line(lx, ly + 2.8, lx + 11.0, ly + 2.8)
        c.line(lx + 11.0, ly + 0.5, lx + 11.0, ly + 5.1)
        c.setFillColor(NEAR_BLACK)
        c.drawString(lx + 14.0, ly, "P95 whisker (pooled 3 runs)")

        # Panel A: Full Linear Scale
        main_top = self.height - 20.0
        main_bot = self.inset_h + self.gap_h + 2.0
        self._draw_main_panel(c, main_top, main_bot)

        # Panel B: Zoomed Sub-Scale Inset
        if self.inset_targets:
            inset_top = self.inset_h
            self._draw_inset_panel(c, inset_top, 4.0)

        c.restoreState()

    def _draw_main_panel(self, c: canvas.Canvas, top: float, bot: float) -> None:
        label_w = 96.0
        right_pad = 102.0
        plot_x = label_w
        plot_w = self.width - label_w - right_pad

        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 7.8)
        c.drawString(10.0, top - 8.0, self.title_main)

        max_val = max(
            max(float(t["summary"][self.primary_key]["p95"]), float(t["summary"][self.secondary_key]["p95"]))
            for t in self.targets
        )
        ticks = nice_ticks(max_val * 1.04, count=5)
        x_max = ticks[-1]

        plot_top = top - 15.0
        row_h = self.row_h_main
        plot_bot = plot_top - len(self.targets) * row_h

        # Vertical gridlines
        for tk in ticks:
            tx = plot_x + (tk / x_max) * plot_w
            c.setStrokeColor(RULE_GRAY if tk > 0 else BLACK)
            c.setLineWidth(0.4 if tk > 0 else 0.7)
            c.line(tx, plot_bot, tx, plot_top)
            c.setFillColor(DARK_GRAY)
            c.setFont("TimesNewRoman", 6.5)
            c.drawCentredString(tx, plot_bot - 7.8, f"{tk:g}")

        c.setFillColor(DARK_GRAY)
        c.setFont("TimesNewRoman-Italic", 6.5)
        c.drawCentredString(plot_x + plot_w / 2, plot_bot - 16.0, "Memory (MiB; 1 MiB = 1,048,576 bytes, linear scale)")

        for idx, t in enumerate(self.targets):
            is_skive = bool(t.get("highlight"))
            ry_top = plot_top - idx * row_h
            ry_bot = ry_top - row_h

            if is_skive:
                c.setFillColor(TINT)
                c.rect(4.0, ry_bot + 0.8, self.width - 8.0, row_h - 1.6, stroke=0, fill=1)

            # Row label
            c.setFillColor(BLACK if is_skive else NEAR_BLACK)
            c.setFont("TimesNewRoman-Bold" if is_skive else "TimesNewRoman", 7.1)
            c.drawRightString(plot_x - 5.0, ry_bot + 7.2, short_name(t))

            p_med = float(t["summary"][self.primary_key]["median"])
            p_p95 = float(t["summary"][self.primary_key]["p95"])
            s_med = float(t["summary"][self.secondary_key]["median"])
            s_p95 = float(t["summary"][self.secondary_key]["p95"])

            pw = max(0.8, (p_med / x_max) * plot_w) if p_med > 0 else 0.0
            p95_x = plot_x + (p_p95 / x_max) * plot_w
            sw = max(0.8, (s_med / x_max) * plot_w) if s_med > 0 else 0.0
            s95_x = plot_x + (s_p95 / x_max) * plot_w

            bar_h = 5.6
            y_p = ry_bot + 8.9
            y_s = ry_bot + 2.2

            # Primary bar
            c.setFillColor(BLACK if is_skive else MID_GRAY)
            c.rect(plot_x, y_p, pw, bar_h, stroke=0, fill=1)
            draw_whisker(c, plot_x + pw, p95_x, y_p + bar_h / 2, color=BLACK, line_width=0.65, cap_half_h=1.8)

            # Secondary bar (hatched)
            draw_hatched_rect(
                c, plot_x, y_s, sw, bar_h,
                fill_color=SOFT_GRAY, hatch_color=DARK_GRAY, border_color=NEAR_BLACK,
                spacing=3.4, hatch_width=0.38, border_width=0.5,
            )
            draw_whisker(c, plot_x + sw, s95_x, y_s + bar_h / 2, color=NEAR_BLACK, line_width=0.6, cap_half_h=1.7)

            # Right-side exact direct data label (3 decimals matching Table 6)
            c.setFillColor(BLACK if is_skive else CHARCOAL)
            c.setFont("CourierNew-Bold" if is_skive else "CourierNew", 5.8)
            c.drawString(plot_x + plot_w + 5.0, y_p + 0.9, f"{p_med:.3f} (P95 {p_p95:.3f})")
            c.setFillColor(DARK_GRAY)
            c.setFont("CourierNew", 5.7)
            c.drawString(plot_x + plot_w + 5.0, y_s + 0.9, f"{s_med:.3f} (P95 {s_p95:.3f})")

        # Column header over right data labels
        c.setFillColor(DARK_GRAY)
        c.setFont("TimesNewRoman-Italic", 6.2)
        c.drawString(plot_x + plot_w + 5.0, plot_top + 2.5, self.right_header)

        # Re-draw crisp left y-axis line over tint
        c.setStrokeColor(BLACK)
        c.setLineWidth(0.7)
        c.line(plot_x, plot_bot, plot_x, plot_top)
        c.line(plot_x, plot_bot, plot_x + plot_w, plot_bot)

    def _draw_inset_panel(self, c: canvas.Canvas, top: float, bot: float) -> None:
        # Divider rule
        c.setStrokeColor(GRAY)
        c.setLineWidth(0.5)
        c.setDash([2, 2])
        c.line(8.0, top + 2.0, self.width - 8.0, top + 2.0)
        c.setDash([])

        label_w = 96.0
        right_pad = 102.0
        plot_x = label_w
        plot_w = self.width - label_w - right_pad

        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 7.6)
        c.drawString(10.0, top - 8.5, self.title_inset)

        max_p95 = max(float(t["summary"][self.primary_key]["p95"]) for t in self.inset_targets)
        ticks = nice_ticks(max(max_p95 * 1.12, 1.0), count=5)
        x_max = ticks[-1]

        plot_top = top - 15.0
        row_h = self.row_h_inset
        plot_bot = plot_top - len(self.inset_targets) * row_h

        for tk in ticks:
            tx = plot_x + (tk / x_max) * plot_w
            c.setStrokeColor(RULE_GRAY if tk > 0 else BLACK)
            c.setLineWidth(0.4 if tk > 0 else 0.7)
            c.line(tx, plot_bot, tx, plot_top)
            c.setFillColor(DARK_GRAY)
            c.setFont("TimesNewRoman", 6.4)
            c.drawCentredString(tx, plot_bot - 7.5, f"{tk:g}")

        c.setFillColor(DARK_GRAY)
        c.setFont("TimesNewRoman-Italic", 6.4)
        c.drawCentredString(plot_x + plot_w / 2, plot_bot - 15.0, f"Zoomed {self.primary_label} scale (0\u2013{x_max:g} MiB, median bar + P95 whisker)")

        for idx, t in enumerate(self.inset_targets):
            is_skive = bool(t.get("highlight"))
            ry_top = plot_top - idx * row_h
            ry_bot = ry_top - row_h

            if is_skive:
                c.setFillColor(TINT)
                c.rect(4.0, ry_bot + 0.7, self.width - 8.0, row_h - 1.4, stroke=0, fill=1)

            c.setFillColor(BLACK if is_skive else NEAR_BLACK)
            c.setFont("TimesNewRoman-Bold" if is_skive else "TimesNewRoman", 7.0)
            c.drawRightString(plot_x - 5.0, ry_bot + 4.3, short_name(t))

            p_med = float(t["summary"][self.primary_key]["median"])
            p_p95 = float(t["summary"][self.primary_key]["p95"])
            bar_h = 7.2
            yb = ry_bot + (row_h - bar_h) / 2.0
            bw = (p_med / x_max) * plot_w
            p95_x = plot_x + (p_p95 / x_max) * plot_w

            c.setFillColor(BLACK if is_skive else MID_GRAY)
            c.rect(plot_x, yb, bw, bar_h, stroke=0, fill=1)
            draw_whisker(c, plot_x + bw, p95_x, yb + bar_h / 2, color=BLACK, line_width=0.72, cap_half_h=2.1)

            c.setFillColor(BLACK if is_skive else CHARCOAL)
            c.setFont("CourierNew-Bold" if is_skive else "CourierNew", 5.8)
            c.drawString(plot_x + plot_w + 5.0, yb + 1.5, f"{p_med:.3f} (P95 {p_p95:.3f})")

        c.setStrokeColor(BLACK)
        c.setLineWidth(0.7)
        c.line(plot_x, plot_bot, plot_x, plot_top)
        c.line(plot_x, plot_bot, plot_x + plot_w, plot_bot)


class DualPanelBarChart(Flowable):
    """Side-by-side 2-panel monochrome horizontal bar chart (pure vector)."""

    def __init__(
        self,
        targets: Sequence[dict[str, Any]],
        left_title: str,
        left_unit: str,
        left_getter,
        right_title: str,
        right_unit: str,
        right_getter,
        left_log: bool = False,
        right_log: bool = False,
        left_fmt=None,
        right_fmt=None,
        legend_text: str = "",
        sort_key=None,
    ):
        super().__init__()
        self.targets = sorted(targets, key=sort_key) if sort_key else list(targets)
        self.left_title = left_title
        self.left_unit = left_unit
        self.left_getter = left_getter
        self.right_title = right_title
        self.right_unit = right_unit
        self.right_getter = right_getter
        self.left_log = left_log
        self.right_log = right_log
        self.left_fmt = left_fmt or (lambda v: f"{v:,.1f}")
        self.right_fmt = right_fmt or (lambda v: f"{v:,.0f}")
        self.legend_text = legend_text
        self.width = BODY_W
        self.row_h = 16.5
        self.header_h = 27.0 if legend_text else 18.0
        self.footer_h = 22.0
        self.height = self.header_h + len(self.targets) * self.row_h + self.footer_h

    def draw(self) -> None:
        c = self.canv
        c.saveState()

        c.setStrokeColor(RULE_GRAY)
        c.setLineWidth(0.5)
        c.rect(0, 0, self.width, self.height, stroke=1, fill=0)

        label_w = 88.0
        panel_gap = 18.0
        panel_w = (self.width - label_w - panel_gap - 10.0) / 2.0
        left_x = label_w
        right_x = label_w + panel_w + panel_gap

        plot_top = self.height - self.header_h
        plot_bot = plot_top - len(self.targets) * self.row_h

        # Optional legend line
        if self.legend_text:
            ly = self.height - 10.5
            c.setFillColor(BLACK)
            c.rect(8.0, ly - 0.5, 8.0, 5.5, stroke=0, fill=1)
            c.setFont("TimesNewRoman", 6.8)
            c.drawString(18.5, ly, "Skive")
            c.setFillColor(MID_GRAY)
            c.rect(42.0, ly - 0.5, 8.0, 5.5, stroke=0, fill=1)
            c.setFillColor(NEAR_BLACK)
            c.drawString(52.5, ly, "Peer")
            c.setFillColor(DARK_GRAY)
            c.setFont("TimesNewRoman-Italic", 6.7)
            c.drawString(76.0, ly, self.legend_text)

        # Panel titles
        title_y = plot_top + 5.0
        c.setFillColor(BLACK)
        c.setFont("TimesNewRoman-Bold", 7.8)
        c.drawString(left_x, title_y, self.left_title)
        c.drawString(right_x, title_y, self.right_title)

        # Subtle highlight rows + shared left-edge labels
        for idx, t in enumerate(self.targets):
            is_skive = bool(t.get("highlight"))
            ry_bot = plot_top - (idx + 1) * self.row_h
            if is_skive:
                c.setFillColor(TINT)
                c.rect(4.0, ry_bot + 1.0, self.width - 8.0, self.row_h - 2.0, stroke=0, fill=1)
            c.setFillColor(BLACK if is_skive else NEAR_BLACK)
            c.setFont("TimesNewRoman-Bold" if is_skive else "TimesNewRoman", 7.1)
            c.drawRightString(label_w - 5.0, ry_bot + 6.5, short_name(t))

        self._draw_panel(c, left_x, panel_w, plot_top, plot_bot, self.left_getter, self.left_unit, self.left_log, self.left_fmt)
        self._draw_panel(c, right_x, panel_w, plot_top, plot_bot, self.right_getter, self.right_unit, self.right_log, self.right_fmt)

        c.restoreState()

    def _draw_panel(self, c, px, pw, plot_top, plot_bot, getter, unit, use_log, val_fmt):
        data_pad = 42.0
        bar_area = pw - data_pad
        vals = [getter(t) for t in self.targets]  # (bar_val, hi_val, optional_base_bar)

        hi_max = max(max(v[0], v[1]) for v in vals)
        if use_log:
            max_exp = max(1, int(math.ceil(math.log10(max(hi_max, 1.0) * 1.15))))
            ticks = [10 ** e for e in range(0, max_exp + 1)]
            def map_x(val: float) -> float:
                v = max(val, 1.0)
                return px + (math.log10(v) / max_exp) * bar_area
            tick_labels = ["1", "10", "100", "1,000", "10,000"][: max_exp + 1]
        else:
            ticks = nice_ticks(hi_max * 1.06, count=4)
            x_max = ticks[-1]
            def map_x(val: float) -> float:
                return px + (max(val, 0.0) / x_max) * bar_area
            tick_labels = [f"{tk:g}" for tk in ticks]

        # Gridlines
        for tk, t_lbl in zip(ticks, tick_labels):
            tx = map_x(tk)
            c.setStrokeColor(RULE_GRAY if tx > px + 0.1 else BLACK)
            c.setLineWidth(0.4 if tx > px + 0.1 else 0.7)
            c.line(tx, plot_bot, tx, plot_top)
            c.setFillColor(DARK_GRAY)
            c.setFont("TimesNewRoman", 6.5)
            c.drawCentredString(tx, plot_bot - 8.2, t_lbl)

        c.setFillColor(DARK_GRAY)
        c.setFont("TimesNewRoman-Italic", 6.5)
        c.drawCentredString(px + bar_area / 2.0, plot_bot - 16.5, unit)

        # Bars
        for idx, (t, entry) in enumerate(zip(self.targets, vals)):
            is_skive = bool(t.get("highlight"))
            bar_val, hi_val = entry[0], entry[1]
            secondary_val = entry[2] if len(entry) > 2 else None
            ry_bot = plot_top - (idx + 1) * self.row_h

            if secondary_val is not None:
                # Two slim paired bars inside row (top = primary/installed, bottom = download)
                bh = 5.4
                yp = ry_bot + 9.4
                ys = ry_bot + 3.2
                pw_bar = max(0.9 if bar_val > 0 else 0.0, map_x(bar_val) - px)
                sw_bar = max(0.9 if secondary_val > 0 else 0.0, map_x(secondary_val) - px)
                c.setFillColor(BLACK if is_skive else MID_GRAY)
                c.rect(px, yp, pw_bar, bh, stroke=0, fill=1)
                c.setFillColor(LIGHT_GRAY)
                c.setStrokeColor(DARK_GRAY)
                c.setLineWidth(0.4)
                c.rect(px, ys, sw_bar, bh, stroke=1, fill=1)

                end_x = max(px + pw_bar, px + sw_bar)
                c.setFillColor(BLACK if is_skive else CHARCOAL)
                c.setFont("CourierNew-Bold" if is_skive else "CourierNew", 5.8)
                c.drawString(end_x + 3.0, yp + 0.6, val_fmt(bar_val))
                c.setFillColor(DARK_GRAY)
                c.setFont("CourierNew", 5.6)
                c.drawString(end_x + 3.0, ys + 0.6, val_fmt(secondary_val))
            else:
                bh = 8.4
                yb = ry_bot + (self.row_h - bh) / 2.0
                bw = max(1.0 if bar_val > 0 else 0.0, map_x(bar_val) - px)
                c.setFillColor(BLACK if is_skive else MID_GRAY)
                c.rect(px, yb, bw, bh, stroke=0, fill=1)

                wh_end = map_x(hi_val)
                draw_whisker(c, px + bw, wh_end, yb + bh / 2.0, color=BLACK, line_width=0.65, cap_half_h=2.0)

                text_x = max(px + bw, wh_end) + 3.0
                c.setFillColor(BLACK if is_skive else CHARCOAL)
                c.setFont("CourierNew-Bold" if is_skive else "CourierNew", 6.0)
                c.drawString(text_x, yb + 1.6, val_fmt(bar_val))

        c.setStrokeColor(BLACK)
        c.setLineWidth(0.7)
        c.line(px, plot_bot, px, plot_top)
        c.line(px, plot_bot, px + bar_area, plot_bot)


# ---------------------------------------------------------------------------
# Booktabs Table Builder
# ---------------------------------------------------------------------------
def make_booktabs_table(
    data: list[list[Any]],
    col_widths: Sequence[float],
    highlight_rows: Sequence[int] = (),
    repeat_rows: int = 1,
    pad_v: float = 4.0,
    pad_h: float = 4.0,
    group_rules: Sequence[int] = (),
    valign: str = "MIDDLE",
) -> Table:
    tbl = Table(data, colWidths=list(col_widths), repeatRows=repeat_rows)
    cmds: list[Any] = [
        ("VALIGN", (0, 0), (-1, -1), valign),
        ("TOPPADDING", (0, 0), (-1, -1), pad_v),
        ("BOTTOMPADDING", (0, 0), (-1, -1), pad_v),
        ("LEFTPADDING", (0, 0), (-1, -1), pad_h),
        ("RIGHTPADDING", (0, 0), (-1, -1), pad_h),
        ("LINEABOVE", (0, 0), (-1, 0), 1.2, BLACK),
        ("LINEBELOW", (0, 0), (-1, 0), 0.6, BLACK),
        ("LINEBELOW", (0, -1), (-1, -1), 1.2, BLACK),
        # Explicitly no vertical lines anywhere
    ]
    for r in highlight_rows:
        cmds.append(("BACKGROUND", (0, r), (-1, r), TINT))
    for r in group_rules:
        cmds.append(("LINEBELOW", (0, r), (-1, r), 0.35, RULE_GRAY))
    tbl.setStyle(TableStyle(cmds))
    return tbl


def make_code_box(text: str, styles: dict[str, ParagraphStyle], width: float = BODY_W) -> Table:
    html_text = esc(text).replace("\n", "<br/>").replace(" ", "&nbsp;")
    p = Paragraph(html_text, styles["code"])
    tbl = Table([[p]], colWidths=[width])
    tbl.setStyle(
        TableStyle(
            [
                ("BACKGROUND", (0, 0), (-1, -1), TINT),
                ("LINEBEFORE", (0, 0), (0, -1), 0.75, DARK_GRAY),
                ("TOPPADDING", (0, 0), (-1, -1), 5.5),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 5.5),
                ("LEFTPADDING", (0, 0), (-1, -1), 8.5),
                ("RIGHTPADDING", (0, 0), (-1, -1), 7.5),
            ]
        )
    )
    return tbl


def make_abstract_box(text: str, styles: dict[str, ParagraphStyle]) -> Table:
    hdr = Paragraph("<b>ABSTRACT</b>", ParagraphStyle(
        "abs_hdr",
        fontName="TimesNewRoman-Bold",
        fontSize=8.5,
        leading=11.0,
        textColor=BLACK,
        alignment=TA_LEFT,
        spaceAfter=3,
    ))
    body = Paragraph(text, styles["abstract_body"])
    tbl = Table([[hdr], [body]], colWidths=[BODY_W])
    tbl.setStyle(
        TableStyle(
            [
                ("BACKGROUND", (0, 0), (-1, -1), TINT),
                ("LINEBEFORE", (0, 0), (0, -1), 1.4, BLACK),
                ("TOPPADDING", (0, 0), (-1, 0), 7.0),
                ("BOTTOMPADDING", (0, 0), (-1, 0), 1.0),
                ("TOPPADDING", (0, 1), (-1, 1), 1.0),
                ("BOTTOMPADDING", (0, 1), (-1, 1), 7.5),
                ("LEFTPADDING", (0, 0), (-1, -1), 10.5),
                ("RIGHTPADDING", (0, 0), (-1, -1), 10.5),
            ]
        )
    )
    return tbl


def para(text: str, style: ParagraphStyle) -> Paragraph:
    return Paragraph(text, style)


def h2(text: str, key: str, styles: dict[str, ParagraphStyle]) -> KeepTogether:
    return KeepTogether([BookmarkMarker(text, key, level=1), Paragraph(esc(text), styles["h2"])])


# ---------------------------------------------------------------------------
# Document Section Builders
# ---------------------------------------------------------------------------
def build_story(
    win_data: dict[str, Any],
    win_sha256: str,
    macos_targets_cfg: dict[str, Any],
    macos_data: dict[str, Any] | None,
    macos_sha256: str | None,
    styles: dict[str, ParagraphStyle],
) -> list[Any]:
    s = styles
    story: list[Any] = []

    win_env = win_data["environment"]
    win_meth = win_data["methodology"]
    win_targets = win_data["targets"]
    win_by_slug = {t["slug"]: t for t in win_targets}

    sk_c = win_by_slug["skive-collapsed"]
    sk_e = win_by_slug["skive-expanded"]
    q_mon = win_by_slug["quota-usage-monitor"]
    cas = win_by_slug["claude-account-switcher"]
    win_cb = win_by_slug["win-codexbar"]
    costats = win_by_slug["costats"]
    cb_win = win_by_slug["codexbar-windows"]

    total_win_samples = sum(int(t["summary"]["total_samples"]) for t in win_targets)
    total_win_runs = sum(len(t["runs"]) for t in win_targets)

    # Derived v0.3.0 -> v0.4.0 deltas
    d_ws_pct = pct_delta(V030_BASELINE["priv_ws_mb"], sk_c["summary"]["priv_ws_mb"]["median"])
    d_cm_pct = pct_delta(V030_BASELINE["priv_commit_mb"], sk_c["summary"]["priv_commit_mb"]["median"])
    d_dl_pct = pct_delta(V030_BASELINE["download_mb"], sk_c["artifact"]["download_mb"])
    d_disk_pct = pct_delta(V030_BASELINE["installed_mb"], sk_c["artifact"]["installed_mb"])
    d_start_pct = pct_delta(V030_BASELINE["startup_cpu_ms"], sk_c["summary"]["startup_cpu_ms"]["median"])
    startup_ratio = V030_BASELINE["startup_cpu_ms"] / sk_c["summary"]["startup_cpu_ms"]["median"]

    # Collapsed -> Expanded delta
    ce_ws = sk_e["summary"]["priv_ws_mb"]["median"] - sk_c["summary"]["priv_ws_mb"]["median"]
    ce_cm = sk_e["summary"]["priv_commit_mb"]["median"] - sk_c["summary"]["priv_commit_mb"]["median"]
    ce_tws = sk_e["summary"]["total_ws_mb"]["median"] - sk_c["summary"]["total_ws_mb"]["median"]
    ce_scpu = sk_e["summary"]["startup_cpu_ms"]["median"] - sk_c["summary"]["startup_cpu_ms"]["median"]
    ce_hnd = sk_e["summary"]["handles"]["median"] - sk_c["summary"]["handles"]["median"]

    # Tick quantum calculation
    logical_cores = int(win_env["logical_cores"])
    tick_pct = (15.625 / (60_000.0 * logical_cores)) * 100.0

    table_num = 1
    def next_table() -> int:
        nonlocal table_num
        n = table_num
        table_num += 1
        return n
    # Date range string
    date_win_base = str(win_meth.get("baseline_merged_from_utc", win_data["generated_at_utc"]))
    date_win_skive = str(win_meth.get("skive_measured_at_utc", win_data["generated_at_utc"]))
    if macos_data is not None:
        date_line = (
            f"Win Skive: {date_win_skive[:10]}; Win Peers: {date_win_base[:10]}; "
            f"macOS: {str(macos_data['generated_at_utc'])[:10]}"
        )
        rig_line = (
            f"{win_env['os']} (Build {win_env['os_build']}), {win_env['cpu']}; "
            f"{macos_data['environment']['os']}, {macos_data['environment']['cpu']}"
        )
    else:
        date_line = f"Skive v0.4.0: {date_win_skive} | Peer Baseline: {date_win_base}"
        rig_line = f"{win_env['os']} Build {win_env['os_build']} \u00b7 {win_env['cpu']} ({win_env['ram_gb']} GB RAM)"

    # -----------------------------------------------------------------------
    # Title Block (Page 1 — no running header)
    # -----------------------------------------------------------------------
    story.append(para(f"TECHNICAL REPORT \u00b7 {REPORT_ID}", s["report_label"]))
    story.append(HorizontalRule(width=BODY_W, thickness=1.5, color=BLACK, space_after=6))
    story.append(para("Skive v0.4.0 Cross-Platform Hardware Footprint &amp; Telemetry Study", s["title"]))
    story.append(
        para(
            "Controlled cold-idle measurements of AI usage monitors across Windows x64 "
            + ("and macOS Apple Silicon" if macos_data else "(with macOS Apple Silicon package reference)"),
            s["subtitle"],
        )
    )

    meta_rows = [
        [
            para("Report Identifier", s["meta_k"]),
            para(f"{REPORT_ID} (Schema v{win_data['schema_version']})", s["meta_v"]),
            para("Subject Release", s["meta_k"]),
            para("Skive v0.4.0 (Gariqz/skive)", s["meta_v"]),
        ],
        [
            para("Measurement Dates", s["meta_k"]),
            para(esc(date_line), s["meta_v"]),
            para("Sampling Protocol", s["meta_k"]),
            para(
                f"{win_meth['runs_per_target']} \u00d7 {win_meth['sample_window_seconds']} s @ "
                f"{win_meth['sample_interval_ms']} ms ({win_meth['warmup_seconds']} s warmup)",
                s["meta_v"],
            ),
        ],
        [
            para("Test Rig(s)", s["meta_k"]),
            para(esc(rig_line), s["meta_v"]),
            para("macOS Telemetry", s["meta_k"]),
            para(
                f"Measured ({len(macos_data['targets'])} targets)"
                if macos_data
                else "Pending bench-macos.sh",
                s["meta_v"],
            ),
        ],
        [
            para("Windows JSON SHA-256", s["meta_k"]),
            Paragraph(
                f"<font face='CourierNew' size='6.7'>{esc(win_sha256)}</font>",
                s["meta_v"],
            ),
            para("Dataset Scope", s["meta_k"]),
            para(
                f"{len(win_targets)} Windows targets, {total_win_runs} trials, {fmt_int(total_win_samples)} samples",
                s["meta_v"],
            ),
        ],
    ]
    if macos_data and macos_sha256:
        meta_rows.append(
            [
                para("macOS JSON SHA-256", s["meta_k"]),
                Paragraph(
                    f"<font face='CourierNew' size='6.7'>{esc(macos_sha256)}</font>",
                    s["meta_v"],
                ),
                para("macOS Dataset Scope", s["meta_k"]),
                para(
                    f"{len(macos_data['targets'])} targets, "
                    f"{sum(len(t['runs']) for t in macos_data['targets'])} trials",
                    s["meta_v"],
                ),
            ]
        )

    meta_tbl = Table(meta_rows, colWidths=[94, 184, 78, 112])
    meta_tbl.setStyle(
        TableStyle(
            [
                ("VALIGN", (0, 0), (-1, -1), "TOP"),
                ("LINEABOVE", (0, 0), (-1, 0), 0.75, BLACK),
                ("LINEBELOW", (0, -1), (-1, -1), 0.75, BLACK),
                ("LINEBELOW", (0, 0), (-1, -2), 0.35, RULE_GRAY),
                ("TOPPADDING", (0, 0), (-1, -1), 3.4),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 3.4),
                ("LEFTPADDING", (0, 0), (-1, -1), 3.0),
                ("RIGHTPADDING", (0, 0), (-1, -1), 3.0),
            ]
        )
    )
    story.append(meta_tbl)
    story.append(Spacer(1, 10))

    # -----------------------------------------------------------------------
    # Abstract
    # -----------------------------------------------------------------------
    abs_text = (
        f"Desktop AI usage monitors remain resident continuously alongside editors, browsers, and terminals. "
        f"This report documents a reproducible cold-idle evaluation of Skive v0.4.0 against five Windows x64 "
        f"peer applications across {total_win_runs} serial trials ({fmt_int(total_win_samples)} pooled samples) "
        f"on {esc(win_env['os'])} Build {esc(win_env['os_build'])} ({esc(win_env['cpu'])}, "
        f"{win_env['ram_gb']} GB RAM). Each run executes inside a fresh per-trial sandbox directory with "
        f"recursive process-tree accounting covering detached WebView2 helpers. In compact collapsed state "
        f"(182\u00d730 px), Skive v0.4.0 consumes a median Private Working Set of "
        f"<b>{sk_c['summary']['priv_ws_mb']['median']:.3f} MiB</b> (P95 {sk_c['summary']['priv_ws_mb']['p95']:.3f} MiB), "
        f"Private Commit of {sk_c['summary']['priv_commit_mb']['median']:.3f} MiB, "
        f"{sk_c['summary']['idle_cpu_pct']['median']:.3f}% steady-state idle CPU, "
        f"{sk_c['summary']['startup_cpu_ms']['median']:.1f} ms startup CPU, "
        f"{int(sk_c['summary']['threads']['median'])} OS threads, and {int(sk_c['summary']['handles']['median'])} handles "
        f"from a {sk_c['artifact']['download_mb']:.2f} MiB archive ({sk_c['artifact']['installed_mb']:.2f} MiB extracted). "
        f"Relative to the prior v0.3.0 Direct2D/WARP build (formerly Brim), replacing WARP with a pure Win32 GDI/DIB "
        f"compositor and lazy DirectWrite text path reduced collapsed Private Working Set by {abs(d_ws_pct):.1f}%, "
        f"Private Commit by {abs(d_cm_pct):.1f}%, thread count from 17 to 9, and startup CPU by {startup_ratio:.1f}\u00d7. "
        f"We report peer advantages directly: Claude Account Switcher records lower startup CPU (15.6 ms) and fewer "
        f"handles (178), Quota Usage Monitor holds a slightly lower Private Commit (3.020 MiB vs. 3.176 MiB), and "
        f"Win-CodexBar tracks over 100 providers. "
    )
    if macos_data:
        m_sk = next((t for t in macos_data["targets"] if t["slug"] == "skive-macos-collapsed"), None)
        if m_sk:
            abs_text += (
                f"On macOS ({esc(macos_data['environment']['os'])}, {esc(macos_data['environment']['cpu'])}), "
                f"collapsed Skive records a median physical footprint of "
                f"{m_sk['summary']['phys_footprint_mb']['median']:.3f} MiB and "
                f"{m_sk['summary']['rss_mb']['median']:.3f} MiB RSS using Mach/libproc counters. "
            )
    else:
        abs_text += (
            "On macOS Apple Silicon, runtime telemetry via Mach/libproc counters is specified in "
            "benchmarks/bench-macos.sh and remains pending execution; only static published package sizes "
            "appear in Section 7 with no extrapolated runtime values."
        )
    story.append(BookmarkMarker("Abstract", "sec_abstract", level=0))
    story.append(make_abstract_box(abs_text, s))

    # -----------------------------------------------------------------------
    # Section 1: Introduction & Research Questions
    # -----------------------------------------------------------------------
    story.append(SectionHeading("1. Introduction and Research Questions", "sec_1", s["h1"], level=0))
    story.append(
        para(
            "Developers using multiple AI coding subscriptions increasingly rely on lightweight status monitors "
            "to track rolling five-hour quotas, weekly limits, and reset timers. Because these utilities sit "
            "resident for full workdays, architectural choices in the UI stack\u2014WebView2/Electron, managed "
            ".NET frameworks (WPF or WinUI 3), Go system-tray bindings, Direct2D/WARP, or direct Win32 GDI\u2014"
            "govern idle memory reservation, background CPU wakeups, thread proliferation, and disk footprint "
            "far more than the JSON parsing logic that fetches quota data.",
            s["body"],
        )
    )
    story.append(
        para(
            "This study documents the empirical methodology and measured results for Skive v0.4.0, a "
            "cross-platform AI quota monitor supporting 15 providers. Earlier Windows releases (v0.3.0, "
            "shipped under the name Brim) rendered the top-bar notch through Direct2D, WIC, and D3D11/WARP. "
            "Skive v0.4.0 replaces that stack with a native Win32 GDI/DIB compositor paired with lazily "
            "initialized DirectWrite glyph rendering. On macOS, Skive ships as a native SwiftUI and AppKit "
            "non-activating panel backed by the <font face='CourierNew' size='9'>skive-cli</font> binary. "
            "Four research questions organize this evaluation:",
            s["body"],
        )
    )
    for tag, body in [
        (
            "RQ1.",
            "How do Skive v0.4.0 collapsed and expanded idle memory, CPU, thread, handle, and disk "
            "footprints compare against published Windows x64 AI usage monitors under identical cold-idle "
            "process-tree accounting?",
        ),
        (
            "RQ2.",
            "What measurable resource deltas resulted from removing Direct2D/WARP in favor of pure Win32 "
            "GDI/DIB compositing, and what incremental cost does lazily initializing DirectWrite introduce "
            "when transitioning from collapsed (182\u00d730 px) to expanded (412\u00d7598 px) state?",
        ),
        (
            "RQ3.",
            "Across which metrics do peer implementations outperform Skive v0.4.0, and what architectural "
            "or functional trade-offs explain those gaps (e.g., provider count, runtime memory reservation, "
            "startup initialization)?",
        ),
        (
            "RQ4.",
            "How should macOS Apple Silicon measurements be collected and reported alongside Windows x64 "
            "data without conflating platform-specific kernel memory definitions?",
        ),
    ]:
        story.append(para(f"<b>{tag}</b> {body}", s["rq_item"]))

    # -----------------------------------------------------------------------
    # Section 2: Experimental Apparatus & Sandbox Isolation
    # -----------------------------------------------------------------------
    story.append(SectionHeading("2. Experimental Apparatus and Sandbox Isolation", "sec_2", s["h1"], level=0))
    t_rig = next_table()
    story.append(
        para(
            "All Windows x64 trials were executed serially on a single physical workstation with no "
            f"concurrent benchmark targets running. Table {t_rig} summarizes the hardware and OS build recorded "
            "directly by <font face='CourierNew' size='9'>benchmarks/bench-windows.ps1</font> via CIM queries.",
            s["body"],
        )
    )

    story.append(para(f"<b>Table {t_rig}.</b> Windows x64 test rig hardware and operating system configuration.", s["table_caption"]))
    rig_data = [
        [para("Property", s["th_l"]), para("Recorded Value", s["th_l"])],
        [para("Operating System", s["td_l"]), para(f"{esc(win_env['os'])} (Build {esc(win_env['os_build'])}, {esc(win_env['arch'])})", s["td_l"])],
        [para("Processor", s["td_l"]), para(f"{esc(win_env['cpu'])} ({win_env['physical_cores']} physical cores, {win_env['logical_cores']} logical threads)", s["td_l"])],
        [para("System Memory", s["td_l"]), para(f"{win_env['ram_gb']} GB (TotalVisibleMemorySize)", s["td_l"])],
        [para("Graphics Adapter", s["td_l"]), para(esc(win_env["gpu"]), s["td_l"])],
        [para("Measurement Harness", s["td_l"]), para("<font face='CourierNew' size='7.3'>benchmarks/bench-windows.ps1</font> (PowerShell + Win32 P/Invoke + CIM)", s["td_l"])],
        [para("Concurrency Mode", s["td_l"]), para("Strict serial execution (1 active target process tree per trial; 2 s cooldown)", s["td_l"])],
    ]
    story.append(make_booktabs_table(rig_data, [130, BODY_W - 130], pad_v=2.5))

    if macos_data:
        menv = macos_data["environment"]
        mmeth = macos_data["methodology"]
        t_mrig = next_table()
        story.append(para(f"<b>Table {t_mrig}.</b> macOS Apple Silicon test rig hardware and operating system configuration.", s["table_caption"]))
        mrig_data = [
            [para("Property", s["th_l"]), para("Recorded Value", s["th_l"])],
            [para("Operating System", s["td_l"]), para(f"{esc(menv['os'])} (Build {esc(menv['os_build'])}, {esc(menv['arch'])})", s["td_l"])],
            [para("Processor", s["td_l"]), para(f"{esc(menv['cpu'])} ({menv['physical_cores']} physical / {menv['logical_cores']} logical cores)", s["td_l"])],
            [para("System Memory", s["td_l"]), para(f"{menv['ram_gb']} GB unified memory (hw.memsize)", s["td_l"])],
            [para("Session Manager", s["td_l"]), para(esc(mmeth.get("session_manager", "unknown")), s["td_l"])],
            [para("Measurement Harness", s["td_l"]), para("<font face='CourierNew' size='7.3'>benchmarks/bench-macos.sh</font> (Python ctypes over libSystem.B.dylib)", s["td_l"])],
        ]
        story.append(make_booktabs_table(mrig_data, [130, BODY_W - 130], pad_v=3.6))

    story.append(h2("2.1 Per-Run Sandbox Environment Isolation", "sec_2_1", s))
    t_env = next_table()
    story.append(
        para(
            "Before launching each trial, the harness allocates a fresh profile directory keyed by a "
            "run-unique token (<font face='CourierNew' size='8.7'>bench-&lt;slug&gt;-r&lt;run&gt;-&lt;rand&gt;</font>) "
            f"and overrides eleven environment variables on Windows (Table {t_env}). This enforces three "
            "experimental invariants: (i) targets remain in an unauthenticated cold-idle state and never "
            "access live host credentials or OAuth tokens; (ii) browser caches, WebView2 profiles, and "
            ".NET bundle extractions cannot carry over between runs; and (iii) the unique marker string "
            "embedded in <font face='CourierNew' size='8.7'>WEBVIEW2_USER_DATA_FOLDER</font> enables "
            "exact attribution of detached helper processes.",
            s["body"],
        )
    )

    story.append(para(f"<b>Table {t_env}.</b> Isolated environment variables assigned per Windows x64 trial (<font face='CourierNew' size='7.8'>bench-windows.ps1</font>).", s["table_caption"]))
    env_rows = [[para("Environment Variable", s["th_l"]), para("Isolation Role and Subdirectory", s["th_l"])]]
    for var, role in WINDOWS_ISOLATED_ENV:
        env_rows.append([para(f"<font face='CourierNew' size='7.2'>{esc(var)}</font>", s["td_l"]), para(esc(role), s["td_l"])])
    story.append(make_booktabs_table(env_rows, [175, BODY_W - 175], pad_v=2.0))
    story.append(
        para(
            "Note: On macOS, bench-macos.sh assigns nine parallel overrides (HOME, CFFIXED_USER_HOME, "
            "XDG_CONFIG_HOME, XDG_DATA_HOME, XDG_CACHE_HOME, SKIVE_DATA_DIR, TMPDIR, SKIVE_BENCH_NO_PROMPTS=1, "
            "and conditional SKIVE_BENCH_EXPAND=1) using the same per-run unique marker pattern.",
            s["note"],
        )
    )

    # -----------------------------------------------------------------------
    # Section 3: Measurement Methodology & Metric Definitions
    # -----------------------------------------------------------------------
    story.append(SectionHeading("3. Measurement Methodology and Metric Definitions", "sec_3", s["h1"], level=0))
    story.append(
        para(
            "Each evaluated target executes serially across 3 cold-idle trials. Diagram 1 depicts the "
            "lifecycle of one trial from process launch through teardown and directory deletion.",
            s["body"],
        )
    )
    story.append(
        KeepTogether(
            [
                ProtocolTimelineDiagram(
                    warmup_s=int(win_meth["warmup_seconds"]),
                    sample_s=int(win_meth["sample_window_seconds"]),
                    interval_ms=int(win_meth["sample_interval_ms"]),
                    cooldown_s=2,
                ),
                para(
                    "<b>Diagram 1.</b> Per-trial sequence used across Windows x64 and macOS harnesses. "
                    "At <i>t</i> = 3.5 s, Skive receives either <font face='CourierNew' size='7.5'>VK_ESCAPE</font> "
                    "(collapsed) or <font face='CourierNew' size='7.5'>WM_APP_WAKE_EXPAND</font> (expanded) on "
                    "Windows, or starts with <font face='CourierNew' size='7.5'>SKIVE_BENCH_EXPAND</font> set on macOS.",
                    s["fig_caption"],
                ),
            ]
        )
    )

    story.append(h2("3.1 Execution Steps and State Verification", "sec_3_1", s))
    for bullet in [
        "<b>Artifact staging and integrity verification:</b> Release binaries are downloaded from upstream GitHub Releases (or staged locally for pre-tag verification). Each archive or executable is checked against its recorded SHA-256 digest via <font face='CourierNew' size='8.7'>Get-FileHash -Algorithm SHA256</font>. Extracted disk footprint (<font face='CourierNew' size='8.7'>installed_bytes</font>, <font face='CourierNew' size='8.7'>file_count</font>) sums all files inside the application directory recursively.",
        "<b>Warmup window (15 s @ 500 ms cadence):</b> Targets launch via <font face='CourierNew' size='8.7'>Process.Start</font> with <font face='CourierNew' size='8.7'>UseShellExecute = $false</font>. Every 500 ms, the harness records the maximum observed <font face='CourierNew' size='8.7'>TotalProcessorTime</font> per PID into <font face='CourierNew' size='8.7'>warmupCpuMax</font> so ephemeral child processes that exit before second 15 remain counted in <font face='CourierNew' size='8.7'>startup_cpu_ms</font>.",
        "<b>Skive window-state verification (~3.5 s post-launch):</b> Skive v0.4.0 launches settled in compact collapsed mode (182\u00d730 px at 96 DPI). At <i>t</i> \u2265 3.5 s, a P/Invoke helper (<font face='CourierNew' size='8.7'>SkiveWindowControl</font>) enumerates top-level windows to locate <font face='CourierNew' size='8.7'>SkiveWindowClass</font> owned by the target root PID. For <font face='CourierNew' size='8.7'>skive-collapsed</font>, it posts <font face='CourierNew' size='8.7'>WM_KEYDOWN</font>/<font face='CourierNew' size='8.7'>WM_KEYUP</font> with <font face='CourierNew' size='8.7'>VK_ESCAPE</font> (0x1B) and verifies <font face='CourierNew' size='8.7'>182x30-&gt;182x30</font> via <font face='CourierNew' size='8.7'>GetWindowRect</font> after 450 ms. For <font face='CourierNew' size='8.7'>skive-expanded</font>, it posts <font face='CourierNew' size='8.7'>WM_APP_WAKE_EXPAND</font> (0x800C, i.e., <font face='CourierNew' size='8.7'>WM_APP + 12</font>) and verifies <font face='CourierNew' size='8.7'>182x30-&gt;412x598</font>.",
        "<b>Steady-state sampling (60 s @ 500 ms cadence):</b> At <i>t</i> = 15 s, per-PID CPU counters are snapshotted into <font face='CourierNew' size='8.7'>cpuBaseline</font> (and merged into <font face='CourierNew' size='8.7'>warmupCpuMax</font>). Over the next 60 s, the harness polls memory, thread, handle, and CPU counters at 500 ms cadence, compensating sleep duration for poll execution time (yielding 117\u2013119 samples per run; wall duration 60.02\u201360.50 s).",
        "<b>Teardown:</b> At <i>t</i> = 75 s, every PID in the resolved process tree is terminated via <font face='CourierNew' size='8.7'>Stop-Process -Force</font>, followed by a 2 s cooldown and recursive deletion of the per-run profile directory.",
    ]:
        story.append(para(f"\u2022\u00a0{bullet}", s["bullet"]))

    story.append(h2("3.2 Recursive Process-Tree Accounting", "sec_3_2", s))
    story.append(
        para(
            "Sampling only the launched root PID severely undercounts multi-process runtimes such as "
            "Tauri 2 / WebView2, which spawn separate browser, GPU, network, storage, and renderer processes "
            "(<font face='CourierNew' size='8.7'>msedgewebview2.exe</font>). At every 500 ms tick, "
            "<font face='CourierNew' size='8.7'>Get-TrackedProcessIds</font> constructs the exact closure "
            "using three rules:",
            s["body"],
        )
    )
    for item in [
        "<b>Harness ancestor exclusion (<font face='CourierNew' size='9'>Get-RunnerAncestorPids</font>):</b> Walks up to 24 <font face='CourierNew' size='8.7'>ParentProcessId</font> links starting from the PowerShell runner PID (<font face='CourierNew' size='8.7'>$PID</font>) and excludes every ancestor so the shell, terminal host, and runner process are never attributed to a target.",
        "<b>Multi-signal seed discovery:</b> Adds the target <font face='CourierNew' size='8.7'>RootPid</font>, any process whose <font face='CourierNew' size='8.7'>ExecutablePath</font> begins with the staged application directory, and any process whose <font face='CourierNew' size='8.7'>CommandLine</font> contains the run-unique profile marker (catching detached WebView2 helpers launched outside the parent directory).",
        "<b>Breadth-first descendant closure:</b> Expands iteratively over <font face='CourierNew' size='8.7'>Win32_Process.ParentProcessId</font> from all seed PIDs to include children and grandchildren while honoring the ancestor exclusion set.",
    ]:
        story.append(para(f"\u2022\u00a0{item}", s["bullet"]))

    story.append(h2("3.3 Windows Metric Definitions, Formulas, and Tick Quantization", "sec_3_3", s))
    t_cnt = next_table()
    story.append(
        para(
            "Windows CIM byte counters are divided by <font face='CourierNew' size='8.7'>1,048,576</font> "
            "(1 MiB, formatted as <font face='CourierNew' size='8.7'>*_mb</font> in JSON) during sampling "
            "and rounded to 3 decimal places in summary statistics (2 decimal places for archive and disk "
            f"sizes). Table {t_cnt} states each counter source, and the equations below define startup CPU, "
            "steady-state idle CPU, and linear-interpolated percentiles.",
            s["body"],
        )
    )

    story.append(para(f"<b>Table {t_cnt}.</b> Windows x64 and macOS kernel telemetry counter mappings.", s["table_caption"]))
    m_rows = [
        [para("Metric Family", s["th_l"]), para("Windows x64 Counter Source", s["th_l"]), para("macOS Darwin Counter Source", s["th_l"])],
        [
            para("Primary Memory", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>WorkingSetPrivate</font> (Win32_PerfRawData_PerfProc_Process)", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>ri_phys_footprint</font> (proc_pid_rusage, RUSAGE_INFO_V2)", s["td_l"]),
        ],
        [
            para("Secondary Memory", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>PrivateBytes</font> (RAM + pagefile commit)", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>ri_resident_size</font> (RSS; ps fallback on reject)", s["td_l"]),
        ],
        [
            para("Total Working Set", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>WorkingSet</font> (includes shared DLLs)", s["td_l"]),
            para("N/A (not directly equivalent on XNU)", s["td_l"]),
        ],
        [
            para("CPU Time", s["td_l"]),
            para("<font face='CourierNew' size='6.8'>Process.TotalProcessorTime</font> (15.625 ms tick)", s["td_l"]),
            para("<font face='CourierNew' size='6.8'>ri_user_time + ri_system_time</font> via mach_timebase_info", s["td_l"]),
        ],
        [
            para("Threads", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>ThreadCount</font>", s["td_l"]),
            para("<font face='CourierNew' size='6.8'>pti_threadnum</font> (PROC_PIDTASKINFO, offset 84)", s["td_l"]),
        ],
        [
            para("Handles / FDs", s["td_l"]),
            para("Sum of <font face='CourierNew' size='6.8'>HandleCount</font>", s["td_l"]),
            para("<font face='CourierNew' size='6.8'>PROC_PIDLISTFDS</font> / sizeof(proc_fdinfo) [= 8 B]", s["td_l"]),
        ],
    ]
    story.append(make_booktabs_table(m_rows, [84, 192, 192], pad_v=2.6))
    story.append(Spacer(1, 5))

    eq_text = (
        "startup_cpu_ms   = sum_{pid in seen} max_{0 <= t <= 15s} cpu_ms(pid, t)\n"
        "steadyDeltaCpuMs = sum_{pid in steady} max(0, cpuSteadyMax[pid] - cpuBaseline[pid])\n"
        "idle_cpu_pct     = (steadyDeltaCpuMs / (wallMs * logicalCores)) * 100.0\n"
        "Get-Percentile(x, P) : sort x ascending; rank = (P / 100.0) * (N - 1);\n"
        "                       lo = floor(rank); hi = ceil(rank); frac = rank - lo;\n"
        "                       return x[lo] + (x[hi] - x[lo]) * frac"
    )
    story.append(make_code_box(eq_text, s))
    story.append(Spacer(1, 4))
    story.append(
        para(
            f"<b>Kernel timer-tick quantization:</b> Windows reports process CPU time in discrete "
            f"15.625 ms (1/64 s) quanta. On this {logical_cores}-thread host over a 60,000 ms steady-state "
            f"window, one kernel tick corresponds to "
            f"<font face='CourierNew' size='8.7'>15.625 / (60,000 \u00d7 {logical_cores}) \u00d7 100 = "
            f"{tick_pct:.4f}%</font> total CPU. Readings of <font face='CourierNew' size='8.7'>0.000%</font> "
            f"therefore indicate zero billed timer ticks during the 60 s window rather than mathematically "
            f"zero executed instructions.",
            s["body"],
        )
    )

    story.append(h2("3.4 Baseline Merging Disclosure (-TargetIds + -MergeExisting)", "sec_3_4", s))
    story.append(
        para(
            f"To re-measure a new Skive release on the identical workstation without needlessly re-executing "
            f"unchanged competitor binaries, <font face='CourierNew' size='8.7'>bench-windows.ps1</font> "
            f"implements <font face='CourierNew' size='8.7'>-TargetIds skive-collapsed,skive-expanded "
            f"-MergeExisting</font>. Under this protocol, competitor versions, SHA-256 digests, download "
            f"sizes, installed sizes, and per-run raw telemetry captured on "
            f"<font face='CourierNew' size='8.7'>{esc(date_win_base)}</font> are retained unmodified without "
            f"extrapolation. Superseded <font face='CourierNew' size='8.7'>brim-collapsed</font> and "
            f"<font face='CourierNew' size='8.7'>brim-expanded</font> records are replaced by fresh "
            f"Skive v0.4.0 trials stamped <font face='CourierNew' size='8.7'>{esc(date_win_skive)}</font>. "
            f"Both timestamps appear explicitly in the JSON metadata under "
            f"<font face='CourierNew' size='8.7'>methodology.baseline_merged_from_utc</font> and "
            f"<font face='CourierNew' size='8.7'>methodology.skive_measured_at_utc</font>.",
            s["body"],
        )
    )

    story.append(h2("3.5 macOS Mach/libproc Telemetry Protocol", "sec_3_5", s))
    story.append(
        para(
            "On Darwin, <font face='CourierNew' size='8.7'>benchmarks/bench-macos.sh</font> mirrors the "
            "3 \u00d7 60 s cold-idle cadence (15 s warmup, 500 ms interval) using direct "
            "<font face='CourierNew' size='8.7'>ctypes</font> bindings into "
            "<font face='CourierNew' size='8.7'>/usr/lib/libSystem.B.dylib</font>. Memory uses "
            "<font face='CourierNew' size='8.7'>proc_pid_rusage(RUSAGE_INFO_V2)</font> to read "
            "<font face='CourierNew' size='8.7'>ri_phys_footprint</font> (the metric displayed by macOS "
            "Activity Monitor) and <font face='CourierNew' size='8.7'>ri_resident_size</font> (RSS), "
            "falling back to <font face='CourierNew' size='8.7'>ps -o rss=,time=</font> only if "
            "<font face='CourierNew' size='8.7'>proc_pid_rusage</font> rejects a hardened process. "
            "Mach ticks (<font face='CourierNew' size='8.7'>ri_user_time + ri_system_time</font>) are "
            "scaled to milliseconds via <font face='CourierNew' size='8.7'>mach_timebase_info</font>. "
            "Runtime stacks are inspected from <font face='CourierNew' size='8.7'>Info.plist</font>, "
            "<font face='CourierNew' size='8.7'>Contents/Frameworks</font>, and "
            "<font face='CourierNew' size='8.7'>otool -L</font> rather than relying solely on declared labels.",
            s["body"],
        )
    )

    # -----------------------------------------------------------------------
    # Section 4: Evaluated Targets, Screening Exclusions & Provenance
    # -----------------------------------------------------------------------
    story.append(SectionHeading("4. Evaluated Targets, Screening Exclusions, and Provenance", "sec_4", s["h1"], level=0))
    t_wman = next_table()
    story.append(
        para(
            f"Table {t_wman} lists the seven measured Windows x64 configurations with exact release version, "
            "asset filename, byte counts, extracted file count, and SHA-256 integrity digest taken directly "
            "from <font face='CourierNew' size='8.7'>results-windows-x64.json</font>. Both Skive rows share "
            "an identical release archive and differ only in window state.",
            s["body"],
        )
    )

    story.append(para(f"<b>Table {t_wman}.</b> Windows x64 evaluated target manifest, artifact sizes, and SHA-256 digests.", s["table_caption"]))
    w_man_rows = [
        [
            para("Target (Version)", s["th_l"]),
            para("Asset Filename", s["th_l"]),
            para("DL Bytes<br/>(MiB)", s["th_r"]),
            para("Disk Bytes<br/>(MiB / Files)", s["th_r"]),
            para("SHA-256 Digest", s["th_l"]),
        ]
    ]
    w_man_hl = []
    for idx, t in enumerate(win_targets, start=1):
        art = t["artifact"]
        is_sk = bool(t.get("highlight"))
        if is_sk:
            w_man_hl.append(idx)
        w_man_rows.append(
            [
                para(
                    f"{esc(t['name'])}<br/><font color='{HEX_DARK_GRAY}' size='6.1'>{esc(t['repo'])} \u00b7 {esc(t['version'])}</font>",
                    s["td_l_b"] if is_sk else s["td_l"],
                ),
                para(f"<font face='CourierNew' size='5.9'>{esc(art['filename'])}</font>", s["td_l"]),
                para(f"{fmt_int(art['download_bytes'])}<br/>({art['download_mb']:.2f})", s["td_r_b"] if is_sk else s["td_r"]),
                para(
                    f"{fmt_int(art['installed_bytes'])}<br/>({art['installed_mb']:.2f} / {int(art['file_count'])})",
                    s["td_r_b"] if is_sk else s["td_r"],
                ),
                para(f"<font face='CourierNew' size='6.2'>{fmt_sha_wrapped(art['sha256'], 32)}</font>", s["td_mono"]),
            ]
        )
    story.append(make_booktabs_table(w_man_rows, [118, 108, 46, 60, 136], highlight_rows=w_man_hl, pad_v=2.8, pad_h=2.5))
    story.append(
        para(
            f"Note: Skive v0.4.0 rows carry measured_at_utc = {date_win_skive}; peer rows retain "
            f"baseline measurements from {date_win_base} unmodified. File counts reflect recursive "
            f"extracted directory contents; Win-CodexBar extracts 23 runtime files from its portable wrapper.",
            s["note"],
        )
    )

    story.append(h2("4.1 Candidate Screening Exclusions", "sec_4_1", s))
    t_exc = next_table()
    story.append(
        para(
            "Two additional Windows candidates failed cold-idle screening and are excluded from quantitative "
            f"comparisons (Table {t_exc}). Four macOS-only utilities cannot execute on Windows x64 and are tracked "
            "separately in Section 7.",
            s["body"],
        )
    )
    story.append(para(f"<b>Table {t_exc}.</b> Excluded Windows x64 candidate binaries.", s["table_caption"]))
    exc_rows = [[para("Repository", s["th_l"]), para("Screening Disposition and Observed Reason", s["th_l"])]]
    for repo, reason in STATIC_WIN_EXCLUSIONS:
        exc_rows.append([para(f"<font face='CourierNew' size='7.4'>{esc(repo)}</font>", s["td_l"]), para(esc(reason), s["td_l"])])
    story.append(make_booktabs_table(exc_rows, [150, BODY_W - 150], pad_v=2.6))

    # -----------------------------------------------------------------------
    # Section 5: Windows x64 Empirical Results & Analysis
    # -----------------------------------------------------------------------
    story.append(PageBreak())
    story.append(SectionHeading("5. Windows x64 Empirical Results and Analysis", "sec_5", s["h1"], level=0))
    t_sum = next_table()
    story.append(
        para(
            f"Table {t_sum} reports pooled summary statistics across all three cold-idle runs per Windows target "
            f"({fmt_int(total_win_samples)} samples total). Figures 1 through 3 visualize memory "
            f"distribution, startup CPU versus thread counts, and download versus extracted disk footprints.",
            s["body"],
        )
    )

    story.append(para(f"<b>Table {t_sum}.</b> Windows x64 pooled cold-idle benchmark summary (3 \u00d7 60 s @ 500 ms; memory in MiB).", s["table_caption"]))
    sum_rows = [
        [
            para("Application (Stack)", s["th_l"]),
            para("Prov.", s["th_r"]),
            para("Priv WS<br/>(Med / P95)", s["th_r"]),
            para("Commit<br/>(Med / P95)", s["th_r"]),
            para("Total WS<br/>(Med)", s["th_r"]),
            para("Idle<br/>CPU", s["th_r"]),
            para("Start CPU<br/>(ms)", s["th_r"]),
            para("P / T / H", s["th_r"]),
            para("DL / Disk<br/>(MiB)", s["th_r"]),
        ]
    ]
    sum_hl = []
    for idx, t in enumerate(win_targets, start=1):
        sm = t["summary"]
        art = t["artifact"]
        is_sk = bool(t.get("highlight"))
        if is_sk:
            sum_hl.append(idx)
        pth = f"{int(sm['processes']['median'])} / {int(sm['threads']['median'])} / {fmt_int(sm['handles']['median'])}"
        sum_rows.append(
            [
                para(
                    f"{esc(t['name'])}<br/><font color='{HEX_DARK_GRAY}' size='5.9'>{esc(t['stack'])} \u00b7 {esc(t['version'])}</font>",
                    s["td_l_b"] if is_sk else s["td_l"],
                ),
                para(esc(t["providers_supported"]), s["td_r_b"] if is_sk else s["td_r"]),
                para(
                    f"{sm['priv_ws_mb']['median']:.3f}<br/>({sm['priv_ws_mb']['p95']:.3f})",
                    s["td_r_b"] if is_sk else s["td_r"],
                ),
                para(
                    f"{sm['priv_commit_mb']['median']:.3f}<br/>({sm['priv_commit_mb']['p95']:.3f})",
                    s["td_r_b"] if is_sk else s["td_r"],
                ),
                para(f"{sm['total_ws_mb']['median']:.3f}", s["td_r_b"] if is_sk else s["td_r"]),
                para(fmt_pct(sm["idle_cpu_pct"]["median"], 3), s["td_r_b"] if is_sk else s["td_r"]),
                para(fmt_ms(sm["startup_cpu_ms"]["median"], 1), s["td_r_b"] if is_sk else s["td_r"]),
                para(pth, s["td_r_b"] if is_sk else s["td_r"]),
                para(f"{art['download_mb']:.2f} /<br/>{art['installed_mb']:.2f}", s["td_r_b"] if is_sk else s["td_r"]),
            ]
        )
    story.append(
        make_booktabs_table(
            sum_rows,
            [128, 32, 48, 48, 36, 33, 39, 56, 48],
            highlight_rows=sum_hl,
            pad_v=2.2,
            pad_h=2.0,
        )
    )
    story.append(
        para(
            "Abbreviations: Prov. = supported providers declared by upstream release; Priv WS = WorkingSetPrivate; "
            "Commit = PrivateBytes; Total WS = WorkingSet (includes shared system DLL mappings); "
            "P / T / H = median processes / threads / handles across pooled samples; DL = archive size.",
            s["note"],
        )
    )

    story.append(Spacer(1, 5))
    story.append(
        KeepTogether(
            [
                MemoryComparisonChart(
                    win_targets,
                    primary_key="priv_ws_mb",
                    secondary_key="priv_commit_mb",
                    primary_label="Private WS",
                    secondary_label="Private Commit",
                    inset_cutoff_mb=3.5,
                    title_main="A. Full-Scale Memory Comparison (Linear Scale, MiB)",
                    title_inset="B. Sub-3.5 MiB Private Working Set Detail (Low-Memory Native Cohort)",
                    right_header="Top: WS / Bot: Commit (MiB)",
                ),
                para(
                    "<b>Figure 1.</b> Windows x64 idle Private Working Set and Private Commit (MiB) across "
                    "3 \u00d7 60 s cold-idle runs, sorted ascending by median Private Working Set. Whiskers "
                    "indicate pooled P95 values. Panel B zooms into the four native targets below 3.5 MiB "
                    "Private WS so sub-megabyte P95 spreads remain legible alongside 119.47 MiB WebView2 "
                    "totals. Note that Claude Account Switcher reserves 46.25 MiB Private Commit despite "
                    "holding 2.64 MiB resident due to Go runtime virtual memory allocation.",
                    s["fig_caption"],
                ),
            ]
        )
    )

    story.append(
        KeepTogether(
            [
                DualPanelBarChart(
                    win_targets,
                    left_title="A. Startup CPU Time (ms)",
                    left_unit="Median ms (whisker: P95)",
                    left_getter=lambda t: (
                        float(t["summary"]["startup_cpu_ms"]["median"]),
                        float(t["summary"]["startup_cpu_ms"]["p95"]),
                    ),
                    right_title="B. Active OS Thread Count",
                    right_unit="Median threads (whisker: max)",
                    right_getter=lambda t: (
                        float(t["summary"]["threads"]["median"]),
                        float(t["summary"]["threads"]["max"]),
                    ),
                    left_fmt=lambda v: f"{v:,.1f}",
                    right_fmt=lambda v: f"{int(round(v))}",
                    legend_text="\u00b7 Sorted ascending by median Private WS",
                    sort_key=lambda t: float(t["summary"]["priv_ws_mb"]["median"]),
                ),
                para(
                    "<b>Figure 2.</b> Windows x64 warmup CPU expenditure (0\u201315 s peak sum, ms) and "
                    "active OS thread count across the full tracked process tree. Claude Account Switcher "
                    "exhibits the lowest startup CPU (15.6 ms) and fewest threads (7), reflecting a minimal "
                    "single-provider Go tray runtime with no persistent panel surface.",
                    s["fig_caption"],
                ),
            ]
        )
    )

    story.append(
        KeepTogether(
            [
                DualPanelBarChart(
                    win_targets,
                    left_title="A. Archive & Disk Footprint (MiB)",
                    left_unit="Top: Extracted / Bot: Download (MiB)",
                    left_getter=lambda t: (
                        float(t["artifact"]["installed_mb"]),
                        float(t["artifact"]["installed_mb"]),
                        float(t["artifact"]["download_mb"]),
                    ),
                    right_title="B. Extracted File Count (log scale)",
                    right_unit="Recursive files (log10 axis)",
                    right_getter=lambda t: (
                        float(t["artifact"]["file_count"]),
                        float(t["artifact"]["file_count"]),
                    ),
                    right_log=True,
                    left_fmt=lambda v: f"{v:.2f}",
                    right_fmt=lambda v: f"{int(round(v))}",
                    legend_text="\u00b7 Left panel: dark = extracted, light = download",
                    sort_key=lambda t: float(t["summary"]["priv_ws_mb"]["median"]),
                ),
                para(
                    "<b>Figure 3.</b> Windows x64 packaged download size, extracted on-disk footprint (MiB), "
                    "and recursive extracted file count (logarithmic axis). CodexBar for Windows ships "
                    "self-contained .NET + WinUI 3 assemblies across 459 files (167.39 MiB), whereas "
                    "single-binary Go and Rust utilities occupy 1 file.",
                    s["fig_caption"],
                ),
            ]
        )
    )

    story.append(h2("5.1 Comparative Observations and Peer Advantages", "sec_5_1", s))
    ws_ratio_win_cb = win_cb["summary"]["priv_ws_mb"]["median"] / sk_c["summary"]["priv_ws_mb"]["median"]
    ws_ratio_costats = costats["summary"]["priv_ws_mb"]["median"] / sk_c["summary"]["priv_ws_mb"]["median"]
    ws_ratio_cbw = cb_win["summary"]["priv_ws_mb"]["median"] / sk_c["summary"]["priv_ws_mb"]["median"]
    ws_ratio_qmon = q_mon["summary"]["priv_ws_mb"]["median"] / sk_c["summary"]["priv_ws_mb"]["median"]
    story.append(
        para(
            f"The seven Windows configurations cluster into three distinct runtime tiers by median "
            f"Private Working Set. The native Rust/Go tier stays below 3 MiB: Skive collapsed "
            f"({sk_c['summary']['priv_ws_mb']['median']:.3f} MiB), Quota Usage Monitor "
            f"({q_mon['summary']['priv_ws_mb']['median']:.3f} MiB, {ws_ratio_qmon:.1f}\u00d7 Skive collapsed), "
            f"Skive expanded ({sk_e['summary']['priv_ws_mb']['median']:.3f} MiB), and Claude Account Switcher "
            f"({cas['summary']['priv_ws_mb']['median']:.3f} MiB). The mid-tier managed WinUI 3 entry, "
            f"CodexBar for Windows, sits an order of magnitude higher at "
            f"{cb_win['summary']['priv_ws_mb']['median']:.3f} MiB ({ws_ratio_cbw:.1f}\u00d7 Skive collapsed) "
            f"with 58 threads and 167.39 MiB on disk. The upper tier comprises .NET 10 WPF (Costats, "
            f"{costats['summary']['priv_ws_mb']['median']:.3f} MiB, {ws_ratio_costats:.1f}\u00d7) and "
            f"Tauri 2 / WebView2 (Win-CodexBar, {win_cb['summary']['priv_ws_mb']['median']:.3f} MiB, "
            f"{ws_ratio_win_cb:.1f}\u00d7, 8 processes, 261 threads, 4,065 handles).",
            s["body"],
        )
    )
    story.append(
        para(
            "An objective engineering assessment must record where peer utilities lead Skive v0.4.0:",
            s["body"],
        )
    )
    for pt in [
        f"<b>Startup CPU, thread count, and handle count:</b> Claude Account Switcher (Go Native Tray, v0.7.0) initializes in a median of <b>{cas['summary']['startup_cpu_ms']['median']:.1f} ms</b> CPU time (one 15.625 ms tick; Run 2 recorded 0.0 ms), compared with {sk_c['summary']['startup_cpu_ms']['median']:.1f} ms for Skive collapsed and {sk_e['summary']['startup_cpu_ms']['median']:.1f} ms for Skive expanded. It also holds fewer median threads ({int(cas['summary']['threads']['median'])} vs. {int(sk_c['summary']['threads']['median'])}) and handles ({int(cas['summary']['handles']['median'])} vs. {int(sk_c['summary']['handles']['median'])}). However, its Go runtime commits {cas['summary']['priv_commit_mb']['median']:.3f} MiB virtual memory ({cas['summary']['priv_commit_mb']['median']/sk_c['summary']['priv_commit_mb']['median']:.1f}\u00d7 Skive collapsed) and targets only 1 provider (Claude).",
        f"<b>Private Commit and handle count among multi-provider native Rust tools:</b> Quota Usage Monitor (v2026.10.2, 7 providers) achieves a median Private Commit of <b>{q_mon['summary']['priv_commit_mb']['median']:.3f} MiB</b>, which is {sk_c['summary']['priv_commit_mb']['median'] - q_mon['summary']['priv_commit_mb']['median']:.3f} MiB lower than Skive collapsed ({sk_c['summary']['priv_commit_mb']['median']:.3f} MiB), and maintains fewer handles ({int(q_mon['summary']['handles']['median'])} vs. {int(sk_c['summary']['handles']['median'])}). Conversely, Skive collapsed retains lower Private WS ({sk_c['summary']['priv_ws_mb']['median']:.3f} vs. {q_mon['summary']['priv_ws_mb']['median']:.3f} MiB), far lower Total WS ({sk_c['summary']['total_ws_mb']['median']:.3f} vs. {q_mon['summary']['total_ws_mb']['median']:.3f} MiB), 0.000% vs. 0.003% idle CPU, and a 26\u00d7 smaller archive (0.94 vs. 24.51 MiB).",
        "<b>Provider ecosystem breadth:</b> Win-CodexBar (v0.70.0) supports <b>100+ providers</b> through its Tauri 2 / WebView2 platform, versus 15 in Skive v0.4.0. Its 8-process tree and 242.47 MiB commit reflect the fixed baseline cost of embedding Chromium-derived WebView2 to render rich multi-provider dashboards.",
        "<b>Run-to-run variance note:</b> Costats Run 3 settled at 95.980 MiB Private WS (114.746 MiB commit) versus 112.172 and 111.445 MiB in Runs 1\u20132, consistent with nondeterministic .NET GC compaction timing during startup. Skive thread medians varied between 9 and 11 across individual trials (pool-level background threads waking briefly) with zero steady-state CPU ticks billed in any of the six Skive runs.",
    ]:
        story.append(para(f"\u2022\u00a0{pt}", s["bullet"]))

    # -----------------------------------------------------------------------
    # Section 6: Architectural Root-Cause Analysis (Zero-WARP Migration)
    # -----------------------------------------------------------------------
    story.append(SectionHeading("6. Architectural Root-Cause Analysis: Zero-WARP Migration", "sec_6", s["h1"], level=0))
    story.append(
        para(
            "Prior v0.3.0 Windows builds (formerly named Brim) created a Direct2D render target backed by "
            "WIC and D3D11/WARP software rasterization for the floating top-bar notch window. Even when "
            "visually idle, initializing D3D11/WARP allocates driver worker threads, shader/pipeline "
            "caches, staging textures, and committed virtual memory pages inside the process address space. "
            "Skive v0.4.0 eliminates Direct2D, WIC, and D3D11/WARP entirely in favor of a pure Win32 GDI/DIB "
            "compositor presenting through <font face='CourierNew' size='8.7'>UpdateLayeredWindow</font> "
            "with <font face='CourierNew' size='8.7'>WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | "
            "WS_EX_NOACTIVATE</font> flags and click-through <font face='CourierNew' size='8.7'>HTTRANSPARENT</font> margins.",
            s["body"],
        )
    )

    t_dlt = next_table()
    story.append(para(f"<b>Table {t_dlt}.</b> Collapsed idle delta from v0.3.0 Direct2D/WARP (Brim) to v0.4.0 Zero-WARP (Skive).", s["table_caption"]))
    delta_rows = [
        [
            para("Metric", s["th_l"]),
            para("v0.3.0 Direct2D/WARP<br/>(Prior Baseline)", s["th_r"]),
            para("v0.4.0 Zero-WARP<br/>(Skive Collapsed)", s["th_r"]),
            para("Absolute Delta", s["th_r"]),
            para("Relative Change", s["th_r"]),
        ],
        [
            para("Private Working Set (MiB)", s["td_l"]),
            para(f"{V030_BASELINE['priv_ws_mb']:.2f}", s["td_r"]),
            para(f"{sk_c['summary']['priv_ws_mb']['median']:.3f}", s["td_r_b"]),
            para(f"{sk_c['summary']['priv_ws_mb']['median'] - V030_BASELINE['priv_ws_mb']:+.3f} MiB", s["td_r"]),
            para(f"{d_ws_pct:.1f}%", s["td_r_b"]),
        ],
        [
            para("Private Commit (MiB)", s["td_l"]),
            para(f"{V030_BASELINE['priv_commit_mb']:.2f}", s["td_r"]),
            para(f"{sk_c['summary']['priv_commit_mb']['median']:.3f}", s["td_r_b"]),
            para(f"{sk_c['summary']['priv_commit_mb']['median'] - V030_BASELINE['priv_commit_mb']:+.3f} MiB", s["td_r"]),
            para(f"{d_cm_pct:.1f}%", s["td_r_b"]),
        ],
        [
            para("Active OS Threads (median)", s["td_l"]),
            para(f"{V030_BASELINE['threads']}", s["td_r"]),
            para(f"{int(sk_c['summary']['threads']['median'])}", s["td_r_b"]),
            para(f"{int(sk_c['summary']['threads']['median']) - V030_BASELINE['threads']:+d}", s["td_r"]),
            para(f"{pct_delta(V030_BASELINE['threads'], sk_c['summary']['threads']['median']):.1f}%", s["td_r_b"]),
        ],
        [
            para("Startup CPU (ms, median)", s["td_l"]),
            para(f"{V030_BASELINE['startup_cpu_ms']:.1f}", s["td_r"]),
            para(f"{sk_c['summary']['startup_cpu_ms']['median']:.1f}", s["td_r_b"]),
            para(f"{sk_c['summary']['startup_cpu_ms']['median'] - V030_BASELINE['startup_cpu_ms']:+.1f} ms", s["td_r"]),
            para(f"{d_start_pct:.1f}% ({startup_ratio:.1f}\u00d7 lower)", s["td_r_b"]),
        ],
        [
            para("Release ZIP Size (MiB)", s["td_l"]),
            para(f"{V030_BASELINE['download_mb']:.2f}", s["td_r"]),
            para(f"{sk_c['artifact']['download_mb']:.2f}", s["td_r_b"]),
            para(f"{sk_c['artifact']['download_mb'] - V030_BASELINE['download_mb']:+.2f} MiB", s["td_r"]),
            para(f"{d_dl_pct:.1f}%", s["td_r_b"]),
        ],
        [
            para("Extracted Disk Size (MiB)", s["td_l"]),
            para(f"{V030_BASELINE['installed_mb']:.2f}", s["td_r"]),
            para(f"{sk_c['artifact']['installed_mb']:.2f}", s["td_r_b"]),
            para(f"{sk_c['artifact']['installed_mb'] - V030_BASELINE['installed_mb']:+.2f} MiB", s["td_r"]),
            para(f"{d_disk_pct:.1f}%", s["td_r_b"]),
        ],
        [
            para("Application Icon (skive.ico, KB)", s["td_l"]),
            para(f"{V030_BASELINE['ico_kb_before']:.1f} (BMP frames)", s["td_r"]),
            para(f"{V030_BASELINE['ico_kb_after']:.1f} (PNG frames)", s["td_r_b"]),
            para(f"{V030_BASELINE['ico_kb_after'] - V030_BASELINE['ico_kb_before']:+.1f} KB", s["td_r"]),
            para(f"{pct_delta(V030_BASELINE['ico_kb_before'], V030_BASELINE['ico_kb_after']):.1f}%", s["td_r_b"]),
        ],
    ]
    story.append(make_booktabs_table(delta_rows, [126, 92, 86, 76, 88], highlight_rows=[], pad_v=1.2))
    story.append(
        para(
            "Source: v0.3.0 baseline figures are documented in README.md; v0.4.0 values come directly from "
            "results-windows-x64.json. Note that icon frame compression reduces skive.ico from 85.3 KB "
            "(uncompressed BMP) to 10.3 KB (PNG-encoded 16\u2013256 px frames).",
            s["note"],
        )
    )

    story.append(h2("6.1 Collapsed-to-Expanded Lazy Initialization Cost", "sec_6_1", s))
    t_ce = next_table()
    story.append(
        para(
            "Comparing <font face='CourierNew' size='8.7'>skive-collapsed</font> and "
            "<font face='CourierNew' size='8.7'>skive-expanded</font> isolates the marginal cost of "
            f"expanding the interactive deck from 182\u00d730 px to 412\u00d7598 px (Table {t_ce}). Because the "
            "compact notch does not load full tabular DirectWrite text layouts or the larger DIB surface, "
            "expanding lazily initializes DirectWrite CPU glyph rendering and allocates the expanded "
            "surface buffer, adding "
            f"<b>+{ce_ws:.3f} MiB</b> Private Working Set, <b>+{ce_cm:.3f} MiB</b> Private Commit, "
            f"<b>+{ce_tws:.3f} MiB</b> Total Working Set (shared system font/DirectWrite DLL pages paged in), "
            f"<b>+{ce_scpu:.1f} ms</b> warmup CPU, and <b>+{int(ce_hnd)}</b> OS handles, while steady-state "
            "idle CPU remains 0.000% and process count remains&nbsp;1.",
            s["body"],
        )
    )
    story.append(para(f"<b>Table {t_ce}.</b> Marginal resource cost of expanding Skive v0.4.0 from collapsed (182\u00d730 px) to expanded (412\u00d7598 px).", s["table_caption"]))
    ce_rows = [
        [para("Metric (Median)", s["th_l"]), para("Collapsed", s["th_r"]), para("Expanded", s["th_r"]), para("Marginal Cost (\u0394)", s["th_r"])],
        [para("Private Working Set (MiB)", s["td_l"]), para(f"{sk_c['summary']['priv_ws_mb']['median']:.3f}", s["td_r"]), para(f"{sk_e['summary']['priv_ws_mb']['median']:.3f}", s["td_r"]), para(f"+{ce_ws:.3f} MiB", s["td_r_b"])],
        [para("Private Commit (MiB)", s["td_l"]), para(f"{sk_c['summary']['priv_commit_mb']['median']:.3f}", s["td_r"]), para(f"{sk_e['summary']['priv_commit_mb']['median']:.3f}", s["td_r"]), para(f"+{ce_cm:.3f} MiB", s["td_r_b"])],
        [para("Total Working Set (MiB)", s["td_l"]), para(f"{sk_c['summary']['total_ws_mb']['median']:.3f}", s["td_r"]), para(f"{sk_e['summary']['total_ws_mb']['median']:.3f}", s["td_r"]), para(f"+{ce_tws:.3f} MiB", s["td_r_b"])],
        [para("Startup CPU (ms)", s["td_l"]), para(f"{sk_c['summary']['startup_cpu_ms']['median']:.1f}", s["td_r"]), para(f"{sk_e['summary']['startup_cpu_ms']['median']:.1f}", s["td_r"]), para(f"+{ce_scpu:.1f} ms", s["td_r_b"])],
        [para("Handles (median)", s["td_l"]), para(f"{int(sk_c['summary']['handles']['median'])}", s["td_r"]), para(f"{int(sk_e['summary']['handles']['median'])}", s["td_r"]), para(f"+{int(ce_hnd)}", s["td_r_b"])],
        [para("Idle CPU (60 s)", s["td_l"]), para("0.000%", s["td_r"]), para("0.000%", s["td_r"]), para("0.000%", s["td_r"])],
    ]
    story.append(make_booktabs_table(ce_rows, [158, 100, 100, 110], pad_v=1.2))

    # -----------------------------------------------------------------------
    # Section 7: macOS Ecosystem Reference / Apple Silicon Results
    # -----------------------------------------------------------------------
    if macos_data is not None:
        story.append(SectionHeading("7. macOS Apple Silicon Empirical Results", "sec_7", s["h1"], level=0))
        menv = macos_data["environment"]
        mmeth = macos_data.get("methodology", {})
        mtargets = macos_data["targets"]
        m_excl = macos_data.get("excluded_candidates", [])
        m_runs_total = sum(len(t["runs"]) for t in mtargets)
        m_samp_total = sum(int(t["summary"]["total_samples"]) for t in mtargets)
        m_fd_note = mmeth.get("fd_accounting_note", "")
        m_comp_ts = mmeth.get("competitors_measured_at_utc")
        m_skive_ts = mmeth.get("skive_measured_at_utc")
        if m_comp_ts and m_skive_ts:
            m_date_clause = (
                f"Skive rows stamped <font face='CourierNew' size='8.2'>{esc(m_skive_ts)}</font>; "
                f"peer rows stamped <font face='CourierNew' size='8.2'>{esc(m_comp_ts)}</font>"
            )
        else:
            m_date_clause = f"captured <font face='CourierNew' size='8.2'>{esc(macos_data['generated_at_utc'])}</font>"

        story.append(
            para(
                f"macOS Apple Silicon runtime measurements were executed natively via "
                f"<font face='CourierNew' size='8.4'>benchmarks/bench-macos.sh</font> on "
                f"{esc(menv['os'])} (Build {esc(menv['os_build'])}, {esc(menv['arch'])}, "
                f"{esc(menv['cpu'])}, {menv['ram_gb']} GB memory; session={esc(mmeth.get('session_manager', 'Aqua'))}; "
                f"{m_date_clause}). "
                f"Across {len(mtargets)} measured targets ({m_runs_total} trials, {fmt_int(m_samp_total)} "
                f"pooled samples), primary memory reports Darwin <font face='CourierNew' size='8.4'>ri_phys_footprint</font> "
                f"alongside resident set size (<font face='CourierNew' size='8.4'>ri_resident_size</font>). "
                f"These figures are analyzed within macOS only and are not directly equated to Windows "
                f"WorkingSetPrivate counts.",
                s["body"],
            )
        )

        # macOS Summary Table
        t_msum = next_table()
        story.append(para(f"<b>Table {t_msum}.</b> macOS Apple Silicon pooled cold-idle benchmark summary (memory in MiB).", s["table_caption"]))
        msum_rows = [
            [
                para("Application (Stack)", s["th_l"]),
                para("Prov.", s["th_r"]),
                para("Phys. Footprint<br/>(Med / P95)", s["th_r"]),
                para("RSS<br/>(Med / P95)", s["th_r"]),
                para("Idle<br/>CPU", s["th_r"]),
                para("Start CPU<br/>(ms)", s["th_r"]),
                para("P / T", s["th_r"]),
                para("DL / Disk<br/>(MiB)", s["th_r"]),
            ]
        ]
        msum_hl = []
        for idx, t in enumerate(mtargets, start=1):
            sm = t["summary"]
            art = t["artifact"]
            is_sk = bool(t.get("highlight"))
            if is_sk:
                msum_hl.append(idx)
            ptf = f"{int(sm['processes']['median'])} / {int(sm['threads']['median'])}"
            msum_rows.append(
                [
                    para(
                        f"{esc(t['name'])}<br/><font color='{HEX_DARK_GRAY}' size='6.4'>{esc(t['stack'])} \u00b7 {esc(t['version'])}</font>",
                        s["td_l_b"] if is_sk else s["td_l"],
                    ),
                    para("Multi-<br/>provider" if t["providers_supported"] == "Multi-provider" else esc(t["providers_supported"]), s["td_r_b"] if is_sk else s["td_r"]),
                    para(f"{sm['phys_footprint_mb']['median']:.3f}<br/>({sm['phys_footprint_mb']['p95']:.3f})", s["td_r_b"] if is_sk else s["td_r"]),
                    para(f"{sm['rss_mb']['median']:.3f}<br/>({sm['rss_mb']['p95']:.3f})", s["td_r_b"] if is_sk else s["td_r"]),
                    para(fmt_pct(sm["idle_cpu_pct"]["median"], 3), s["td_r_b"] if is_sk else s["td_r"]),
                    para(fmt_ms(sm["startup_cpu_ms"]["median"], 1), s["td_r_b"] if is_sk else s["td_r"]),
                    para(ptf, s["td_r_b"] if is_sk else s["td_r"]),
                    para(f"{art['download_mb']:.2f} /<br/>{art['installed_mb']:.2f}", s["td_r_b"] if is_sk else s["td_r"]),
                ]
            )
        story.append(make_booktabs_table(msum_rows, [126, 52, 62, 58, 36, 44, 38, 52], highlight_rows=msum_hl, pad_v=3.3, pad_h=2.6))
        if m_fd_note:
            story.append(para(f"Note: {esc(m_fd_note)}", s["note"]))

        # Fig 4 & Fig 5 (only when macOS JSON exists)
        story.append(Spacer(1, 5))
        story.append(
            KeepTogether(
                [
                    MemoryComparisonChart(
                        mtargets,
                        primary_key="phys_footprint_mb",
                        secondary_key="rss_mb",
                        primary_label="Phys Footprint",
                        secondary_label="RSS",
                        inset_cutoff_mb=20.0,
                        title_main="A. macOS Physical Footprint & RSS (Linear Scale, MiB)",
                        title_inset="B. Compact Native Physical Footprint Detail (MiB)",
                        right_header="Top: Phys FP / Bot: RSS (MiB)",
                    ),
                    para(
                        "<b>Figure 4.</b> macOS Apple Silicon idle physical footprint "
                        "(<font face='CourierNew' size='7.4'>ri_phys_footprint</font>) and resident set size "
                        "(RSS) across 3 \u00d7 60 s cold-idle runs with pooled P95 whiskers.",
                        s["fig_caption"],
                    ),
                ]
            )
        )
        story.append(
            KeepTogether(
                [
                    DualPanelBarChart(
                        mtargets,
                        left_title="A. Startup CPU Time (ms)",
                        left_unit="Median ms (whisker: P95)",
                        left_getter=lambda t: (
                            float(t["summary"]["startup_cpu_ms"]["median"]),
                            float(t["summary"]["startup_cpu_ms"]["p95"]),
                        ),
                        right_title="B. Active Thread Count",
                        right_unit="Median threads (whisker: max)",
                        right_getter=lambda t: (
                            float(t["summary"]["threads"]["median"]),
                            float(t["summary"]["threads"]["max"]),
                        ),
                        left_fmt=lambda v: f"{v:,.1f}",
                        right_fmt=lambda v: f"{int(round(v))}",
                        legend_text="\u00b7 Sorted ascending by median ri_phys_footprint",
                        sort_key=lambda t: float(t["summary"]["phys_footprint_mb"]["median"]),
                    ),
                    para(
                        "<b>Figure 5.</b> macOS Apple Silicon startup CPU expenditure (Mach ticks converted "
                        "via <font face='CourierNew' size='7.4'>mach_timebase_info</font>) and active thread "
                        "count across the tracked process tree.",
                        s["fig_caption"],
                    ),
                ]
            )
        )

        # macOS SHA-256 manifest
        t_mman = next_table()
        story.append(para(f"<b>Table {t_mman}.</b> macOS Apple Silicon evaluated target manifest and SHA-256 digests.", s["table_caption"]))
        mm_rows = [
            [
                para("Target (Version)", s["th_l"]),
                para("Asset Filename", s["th_l"]),
                para("DL Bytes<br/>(MiB)", s["th_r"]),
                para("Disk Bytes<br/>(MiB / Files)", s["th_r"]),
                para("SHA-256 Digest", s["th_l"]),
            ]
        ]
        mm_hl = []
        for idx, t in enumerate(mtargets, start=1):
            art = t["artifact"]
            is_sk = bool(t.get("highlight"))
            if is_sk:
                mm_hl.append(idx)
            mm_rows.append(
                [
                    para(f"{esc(t['name'])}<br/><font color='{HEX_DARK_GRAY}' size='6.1'>{esc(t['repo'])} \u00b7 {esc(t['version'])}</font>", s["td_l_b"] if is_sk else s["td_l"]),
                    para(f"<font face='CourierNew' size='5.9'>{esc(art['filename'])}</font>", s["td_l"]),
                    para(f"{fmt_int(art['download_bytes'])}<br/>({art['download_mb']:.2f})", s["td_r_b"] if is_sk else s["td_r"]),
                    para(f"{fmt_int(art['installed_bytes'])}<br/>({art['installed_mb']:.2f} / {int(art['file_count'])})", s["td_r_b"] if is_sk else s["td_r"]),
                    para(f"<font face='CourierNew' size='6.2'>{fmt_sha_wrapped(art['sha256'], 32)}</font>", s["td_mono"]),
                ]
            )
        story.append(make_booktabs_table(mm_rows, [118, 108, 46, 60, 136], highlight_rows=mm_hl, pad_v=2.8, pad_h=2.5))

        if m_excl:
            t_mexc = next_table()
            story.append(para(f"<b>Table {t_mexc}.</b> Excluded macOS candidate targets reported by bench-macos.sh.", s["table_caption"]))
            me_rows = [[para("Target (Version)", s["th_l"]), para("Repository", s["th_l"]), para("Exclusion Reason", s["th_l"])]]
            for ex in m_excl:
                me_rows.append([para(f"{esc(ex.get('name', ex.get('slug', '')))} ({esc(ex.get('version', ''))})", s["td_l"]), para(f"<font face='CourierNew' size='7'>{esc(ex.get('repo', ''))}</font>", s["td_l"]), para(esc(ex.get("reason", "")), s["td_l"])])
            story.append(make_booktabs_table(me_rows, [120, 128, BODY_W - 248], pad_v=3.2))
    else:
        story.append(SectionHeading("7. macOS Ecosystem Reference (Pending Runtime Telemetry)", "sec_7", s["h1"], level=0))
        story.append(
            para(
                "Cross-platform macOS Apple Silicon runtime measurements have not yet been executed on "
                "Darwin hardware; no runtime memory, CPU, thread, or file-descriptor figures are estimated "
                "or extrapolated in this edition. The executable harness "
                "<font face='CourierNew' size='8.7'>benchmarks/bench-macos.sh</font> and target manifest "
                "<font face='CourierNew' size='8.7'>benchmarks/bench-targets-macos.json</font> are finalized "
                "and ready to run on an Apple Silicon host. Passing the generated "
                "<font face='CourierNew' size='8.7'>results-macos-arm64.json</font> file to this report "
                "generator automatically populates the empirical macOS chapter, vector charts (Figures 4\u20135), "
                "SHA-256 manifest, and Appendix B raw telemetry tables.",
                s["body"],
            )
        )
        t_mref = next_table()
        story.append(para(f"<b>Table {t_mref}.</b> Static published macOS target manifest (runtime telemetry pending <font face='CourierNew' size='7.6'>bench-macos.sh</font>).", s["table_caption"]))
        mref_rows = [
            [
                para("Target", s["th_l"]),
                para("Declared Stack", s["th_l"]),
                para("Version", s["th_r"]),
                para("Asset Filename", s["th_l"]),
                para("Archive Size<br/>(Bytes / MiB)", s["th_r"]),
                para("Runtime Status", s["th_c"]),
            ]
        ]
        mref_hl = []
        for idx, t in enumerate(macos_targets_cfg.get("targets", []), start=1):
            is_sk = bool(t.get("highlight"))
            if is_sk:
                mref_hl.append(idx)
            dl_b = t.get("download_bytes")
            dl_txt = f"{fmt_int(dl_b)}<br/>({dl_b / 1048576.0:.2f})" if dl_b else "Local build"
            asset_txt = esc(t.get("download_asset", "Skive.app (local)"))
            mref_rows.append(
                [
                    para(f"{esc(t['display_name'])}<br/><font color='{HEX_DARK_GRAY}' size='5.9'>{esc(t['repo'])}</font>", s["td_l_b"] if is_sk else s["td_l"]),
                    para(esc(t["stack"]), s["td_l"]),
                    para(esc(t["version"]), s["td_r"]),
                    para(f"<font face='CourierNew' size='6.0'>{asset_txt}</font>", s["td_l"]),
                    para(dl_txt, s["td_r"]),
                    para("Pending Darwin run", s["td_c"]),
                ]
            )
        story.append(make_booktabs_table(mref_rows, [114, 84, 34, 118, 62, 56], highlight_rows=mref_hl, pad_v=2.6, pad_h=2.2))
        note_parts = [
            f"{repo}: {ver} ({sz})" for repo, (ver, sz) in PRIOR_MACOS_SCREENING_NOTES.items()
        ]
        story.append(
            para(
                "Note: Earlier Windows screening documentation (METHODOLOGY.md) cited prior macOS releases "
                "at the time of the December 9, 2026 baseline (" + "; ".join(note_parts) + "). "
                f"Table {t_mref} reflects the updated target manifest in bench-targets-macos.json.",
                s["note"],
            )
        )

    # -----------------------------------------------------------------------
    # Section 8: Threats to Validity & Methodological Limitations
    # -----------------------------------------------------------------------
    story.append(SectionHeading("8. Threats to Validity and Methodological Limitations", "sec_8", s["h1"], level=0))
    for label, text in [
        (
            "Single-host generalizability:",
            f"All Windows measurements originate from one workstation ({esc(win_env['cpu'])}, "
            f"{win_env['ram_gb']} GB RAM, {esc(win_env['os'])} Build {esc(win_env['os_build'])}). "
            "Absolute startup CPU milliseconds, thread scheduling, and driver behavior vary across CPU "
            "microarchitectures, Windows builds, and discrete GPU drivers. Relative architectural tiers "
            "should generalize better than point values.",
        ),
        (
            "Unauthenticated cold-idle versus authenticated polling:",
            "Sandbox isolation intentionally prevents applications from loading real OAuth tokens or "
            "querying live HTTPS endpoints. Active polling adds TLS session buffers, JSON parse allocations, "
            "periodic HTTP client threads, and ledger disk writes not exercised here. Findings quantify "
            "resident baseline overhead rather than peak refresh load.",
        ),
        (
            "Temporal baseline merge split:",
            f"Skive v0.4.0 trials ({esc(date_win_skive)}) were merged onto unchanged peer rows from "
            f"{esc(date_win_base)} on the same hardware build. While OS version, hardware, and harness "
            "script parameters match, minor background OS maintenance or Windows Defender signature "
            "differences between the two dates cannot be eliminated completely.",
        ),
        (
            "OS working-set trimming and paging:",
            "Windows trims unreferenced resident pages under idle conditions, which explains why Skive "
            "collapsed Private WS reaches a minimum of 0.574 MiB (median 0.789 MiB) while Private Commit "
            "remains near 3.176 MiB. Private Commit provides a trim-invariant complement to Private WS "
            "and is always reported alongside it.",
        ),
        (
            "Non-comparability of Windows and macOS memory metrics:",
            "Windows WorkingSetPrivate excludes shared DLL pages and pagefile-backed commit; Darwin "
            "ri_phys_footprint counts dirty anonymous pages, compressed memory, and purgeable/graphics "
            "allocations accounted to the process. Cross-OS comparisons must never treat these two "
            "counters as identical quantities.",
        ),
        (
            "Windows kernel timer quantization:",
            f"Because Process.TotalProcessorTime advances in 15.625 ms increments ({tick_pct:.4f}% per "
            f"tick over 60 s across {logical_cores} logical threads), ultra-low background activity below "
            "one tick rounds down to 0.000%. Hardware performance counters or ETW sampling would be "
            "required to distinguish sub-tick wakeups.",
        ),
    ]:
        story.append(para(f"\u2022\u00a0<b>{label}</b> {text}", s["bullet"]))

    # -----------------------------------------------------------------------
    # Section 9: Reproducibility Protocol
    # -----------------------------------------------------------------------
    story.append(SectionHeading("9. Reproducibility Protocol", "sec_9", s["h1"], level=0))
    story.append(
        para(
            "All scripts, manifests, and raw telemetry JSON snapshots live under the repository "
            "<font face='CourierNew' size='8.7'>benchmarks/</font> directory. Commands below reproduce "
            "the full Windows x64 sweep, the Skive-only merge sweep, macOS collection, and PDF compilation.",
            s["body"],
        )
    )
    repro_cmds = (
        "# Windows x64 — Full cold-idle sweep across all 7 targets\n"
        ".\\benchmarks\\bench-windows.ps1 -FetchMissing -CleanupSandbox\n\n"
        "# Windows x64 — Re-measure Skive only and merge onto preserved competitor baseline\n"
        ".\\benchmarks\\bench-windows.ps1 -TargetIds skive-collapsed,skive-expanded `\n"
        "    -MergeExisting -CleanupSandbox\n\n"
        "# macOS Apple Silicon — Native Mach/libproc cold-idle sweep\n"
        "bash benchmarks/bench-macos.sh --fetch-missing --cleanup-sandbox\n\n"
        "# Rebuild and verify this technical report PDF (auto-detects results-macos-arm64.json)\n"
        "python benchmarks/build_methodology_pdf.py --verify"
    )
    story.append(make_code_box(repro_cmds, s))
    story.append(Spacer(1, 5))

    t_par = next_table()
    story.append(para(f"<b>Table {t_par}.</b> Key configurable harness parameters (<font face='CourierNew' size='7.6'>bench-windows.ps1</font>).", s["table_caption"]))
    p_rows = [
        [para("Parameter", s["th_l"]), para("Default", s["th_l"]), para("Purpose", s["th_l"])],
        [para("<font face='CourierNew' size='7.2'>-TargetIds</font>", s["td_l"]), para("all", s["td_l"]), para("Comma-separated or array of target slugs to execute.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-MergeExisting</font>", s["td_l"]), para("$false", s["td_l"]), para("Merge fresh rows into existing -OutJson while retaining unmodified peer rows.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-Runs</font>", s["td_l"]), para("3", s["td_l"]), para("Number of serial cold-idle trials per target.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-WarmupSec</font>", s["td_l"]), para("15", s["td_l"]), para("Warmup duration before capturing steady-state CPU baseline.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-SampleSec</font>", s["td_l"]), para("60", s["td_l"]), para("Steady-state polling window duration per trial.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-IntervalMs</font>", s["td_l"]), para("500", s["td_l"]), para("Target polling cadence in milliseconds.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-SandboxRoot</font>", s["td_l"]), para("%TEMP%\\skive-bench-sandbox", s["td_l"]), para("Staging and per-run isolated profile root directory.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-OutJson</font>", s["td_l"]), para("benchmarks\\results-windows-x64.json", s["td_l"]), para("Destination path for structured schema v1 JSON telemetry.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-FetchMissing</font>", s["td_l"]), para("$false", s["td_l"]), para("Download missing release binaries from pinned upstream URLs.", s["td_l"])],
        [para("<font face='CourierNew' size='7.2'>-CleanupSandbox</font>", s["td_l"]), para("$false", s["td_l"]), para("Remove sandbox root directory after completion.", s["td_l"])],
    ]
    story.append(make_booktabs_table(p_rows, [78, 140, BODY_W - 218], pad_v=1.2))
    story.append(
        para(
            f"Windows dataset SHA-256 (<font face='CourierNew' size='6.4'>results-windows-x64.json</font>): "
            f"<font face='CourierNew' size='6.4'>{esc(win_sha256)}</font>"
            + (
                f"<br/>macOS dataset SHA-256 (<font face='CourierNew' size='6.4'>results-macos-arm64.json</font>): "
                f"<font face='CourierNew' size='6.4'>{esc(macos_sha256)}</font>"
                if macos_sha256
                else ""
            ),
            s["note"],
        )
    )

    # -----------------------------------------------------------------------
    # Appendix A: Complete Per-Run Raw Telemetry (Windows x64)
    # -----------------------------------------------------------------------
    story.append(PageBreak())
    story.append(SectionHeading("Appendix A. Complete Per-Run Raw Telemetry (Windows x64)", "app_a", s["h1"], level=0))
    story.append(
        para(
            f"Table A1 enumerates all {total_win_runs} individual cold-idle runs recorded in "
            f"<font face='CourierNew' size='8.5'>results-windows-x64.json</font>. Values correspond "
            f"directly to the JSON run records without rounding modification beyond fixed-width display.",
            s["body_tight"],
        )
    )
    story.append(para("<b>Table A1.</b> Windows x64 per-run telemetry across all 7 evaluated targets (Runs 1\u20133).", s["table_caption"]))

    app_rows = [
        [
            para("Target", s["app_th_l"]),
            para("R", s["app_th_r"]),
            para("n", s["app_th_r"]),
            para("Wall<br/>(ms)", s["app_th_r"]),
            para("State", s["app_th_l"]),
            para("Start<br/>(ms)", s["app_th_r"]),
            para("Idle<br/>CPU%", s["app_th_r"]),
            para("Priv WS<br/>Med (P95)", s["app_th_r"]),
            para("Priv WS<br/>Min / Max", s["app_th_r"]),
            para("Commit<br/>Med (P95)", s["app_th_r"]),
            para("P / T / H", s["app_th_r"]),
        ]
    ]
    app_hl = []
    app_groups = []
    row_i = 0
    for t_idx, t in enumerate(win_targets):
        is_sk = bool(t.get("highlight"))
        for r_idx, run in enumerate(t["runs"]):
            row_i += 1
            if is_sk:
                app_hl.append(row_i)
            st = run.get("collapse_state") or "\u2014"
            pws = run["priv_ws_mb"]
            pcm = run["priv_commit_mb"]
            pth = f"{int(run['procs_median'])}/{run['threads_median']:g}/{int(run['handles_median'])}"
            label = short_name(t) if r_idx == 0 else ""
            app_rows.append(
                [
                    para(esc(label), s["app_td_l_b"] if is_sk else s["app_td_l"]),
                    para(str(run["run"]), s["app_td_r"]),
                    para(str(run["samples"]), s["app_td_r"]),
                    para(f"{float(run['wall_ms']):,.1f}", s["app_td_r"]),
                    para(f"<font face='CourierNew' size='5.0'>{esc(st)}</font>", s["app_td_l"]),
                    para(f"{float(run['startup_cpu_ms']):,.2f}", s["app_td_r"]),
                    para(f"{float(run['idle_cpu_pct']):.4f}", s["app_td_r"]),
                    para(f"{pws['median']:.3f} ({pws['p95']:.3f})", s["app_td_r_b"] if is_sk else s["app_td_r"]),
                    para(f"{pws['min']:.3f}/{pws['max']:.3f}", s["app_td_r"]),
                    para(f"{pcm['median']:.3f} ({pcm['p95']:.3f})", s["app_td_r_b"] if is_sk else s["app_td_r"]),
                    para(pth, s["app_td_r"]),
                ]
            )
        if t_idx < len(win_targets) - 1:
            app_groups.append(row_i)

    story.append(
        make_booktabs_table(
            app_rows,
            [62, 10, 14, 33, 56, 28, 27, 63, 57, 66, 52],
            highlight_rows=app_hl,
            group_rules=app_groups,
            repeat_rows=1,
            pad_v=1.5,
            pad_h=1.3,
        )
    )
    story.append(
        para(
            "Column key: R = trial index; n = collected 500 ms samples; Wall = steady-state Stopwatch elapsed ms; "
            "State = GetWindowRect verification transition for Skive rows; Start = warmupCpuMax sum (ms); "
            "Idle CPU% = steady-state delta across 16 logical threads; P / T / H = per-run median processes / threads / handles.",
            s["note"],
        )
    )

    # -----------------------------------------------------------------------
    # Optional Appendix B: Complete Per-Run Raw Telemetry (macOS)
    # -----------------------------------------------------------------------
    if macos_data is not None:
        story.append(PageBreak())
        story.append(SectionHeading("Appendix B. Complete Per-Run Raw Telemetry (macOS)", "app_b", s["h1"], level=0))
        m_total_runs = sum(len(t["runs"]) for t in macos_data["targets"])
        story.append(
            para(
                f"Table B1 enumerates all {m_total_runs} individual cold-idle runs recorded in "
                f"<font face='CourierNew' size='8.5'>results-macos-arm64.json</font>.",
                s["body_tight"],
            )
        )
        story.append(para("<b>Table B1.</b> macOS Apple Silicon per-run telemetry across all evaluated targets.", s["table_caption"]))
        b_rows = [
            [
                para("Target", s["app_th_l"]),
                para("R", s["app_th_r"]),
                para("n", s["app_th_r"]),
                para("Wall<br/>(ms)", s["app_th_r"]),
                para("State", s["app_th_l"]),
                para("Start<br/>(ms)", s["app_th_r"]),
                para("Idle<br/>CPU%", s["app_th_r"]),
                para("Phys FP<br/>Med (P95)", s["app_th_r"]),
                para("Phys FP<br/>Min / Max", s["app_th_r"]),
                para("RSS<br/>Med (P95)", s["app_th_r"]),
                para("P / T / FDs*", s["app_th_r"]),
            ]
        ]
        b_hl, b_groups = [], []
        br = 0
        for ti, t in enumerate(macos_data["targets"]):
            is_sk = bool(t.get("highlight"))
            for ri, run in enumerate(t["runs"]):
                br += 1
                if is_sk:
                    b_hl.append(br)
                pf = run["phys_footprint_mb"]
                rs = run["rss_mb"]
                fd_val = run.get("fds_median")
                fd_str = f"{int(fd_val)}" if (fd_val is not None and t.get("fd_exact", False)) else ("\u2014" if fd_val is None else f"{int(fd_val)}\u2020")
                ptf = f"{int(run['procs_median'])}/{int(run['threads_median'])}/{fd_str}"
                b_rows.append(
                    [
                        para(esc(short_name(t) if ri == 0 else ""), s["app_td_l_b"] if is_sk else s["app_td_l"]),
                        para(str(run["run"]), s["app_td_r"]),
                        para(str(run["samples"]), s["app_td_r"]),
                        para(f"{float(run['wall_ms']):,.1f}", s["app_td_r"]),
                        para(esc(run.get("panel_state") or "\u2014"), s["app_td_l"]),
                        para(f"{float(run['startup_cpu_ms']):,.2f}", s["app_td_r"]),
                        para(f"{float(run['idle_cpu_pct']):.4f}", s["app_td_r"]),
                        para(f"{pf['median']:.3f} ({pf['p95']:.3f})", s["app_td_r_b"] if is_sk else s["app_td_r"]),
                        para(f"{pf['min']:.3f}/{pf['max']:.3f}", s["app_td_r"]),
                        para(f"{rs['median']:.3f} ({rs['p95']:.3f})", s["app_td_r_b"] if is_sk else s["app_td_r"]),
                        para(ptf, s["app_td_r"]),
                    ]
                )
            if ti < len(macos_data["targets"]) - 1:
                b_groups.append(br)
        story.append(
            make_booktabs_table(
                b_rows,
                [72, 10, 14, 34, 42, 32, 28, 62, 56, 62, 56],
                highlight_rows=b_hl,
                group_rules=b_groups,
                repeat_rows=1,
                pad_v=1.5,
                pad_h=1.4,
            )
        )
        story.append(
            para(
                "Column key: R = trial index; n = collected 500 ms samples; Wall = steady-state elapsed ms; "
                "State = Skive panel mode; Start = warmup peak CPU sum (ms); Idle CPU% = steady-state delta "
                "across logical cores; P / T / FDs* = median processes / threads / file descriptors. "
                "\u2020Values marked \u2020 originate from an initial single-call PROC_PIDLISTFDS NULL-buffer hint "
                "(fd_nfiles + 20) prior to the 2-step buffer patch and are not directly comparable to exact "
                "2-step open FD counts on rows without \u2020.",
                s["note"],
            )
        )

    # -----------------------------------------------------------------------
    # References (IEEE Numbered)
    # -----------------------------------------------------------------------
    story.append(Spacer(1, 2))
    refs_block = [SectionHeading("References", "sec_refs", s["h1"], level=0)]
    refs_block[0].spaceBefore = 6
    refs_block[0].spaceAfter = 3
    refs = [
        '[1] Skive Contributors, \u201cSkive v0.4.0 Release Archive (Skive-Windows-x64.zip) and Source Repository,\u201d GitHub, Dec. 2026. Available: <font face="CourierNew" size="7.2">https://github.com/Gariqz/skive/releases/tag/v0.4.0</font>.',
        '[2] SnlperStripes, \u201cClaude Account Switcher v0.7.0 (claude-account-switcher-windows-amd64.exe),\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/SnlperStripes/claude-account-switcher/releases/tag/v0.7.0</font>.',
        '[3] rozsazoltan, \u201cQuota Usage Monitor v2026.10.2 (quota-usage.exe),\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/rozsazoltan/quota-usage-monitor/releases/tag/v2026.10.2</font>.',
        '[4] dontcallmejames, \u201cCodexBar for Windows v0.25.8 (CodexBar-Windows-0.25.8-win-x64.zip),\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/dontcallmejames/CodexBar-Windows/releases/tag/v0.25.8</font>.',
        '[5] fmdz387, \u201cCostats v1.4.6 (costats-win-x64-v1.4.6.zip),\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/fmdz387/costats/releases/tag/v1.4.6</font>.',
        '[6] nesszer, \u201cWin-CodexBar v0.70.0 (CodexBar-0.70.0-portable.exe),\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/nesszer/Win-CodexBar/releases/tag/v0.70.0</font>.',
        '[7] P. Steinberger, \u201cCodexBar for macOS v0.88.1,\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/steipete/CodexBar/releases/tag/v0.88.1</font>.',
        '[8] R. Ebers, \u201cOpenUsage v0.8.2,\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/robinebers/openusage/releases/tag/v0.8.2</font>.',
        '[9] H. Elfayome, \u201cClaude Usage Tracker v3.5.0,\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/hamed-elfayome/Claude-Usage-Tracker/releases/tag/v3.5.0</font>.',
        '[10] B. Gon, \u201cAI Usage Menubar v0.7.0,\u201d GitHub Releases. Available: <font face="CourierNew" size="7.2">https://github.com/burakgon/ai-usage-menubar/releases/tag/v0.7.0</font>.',
        '[11] Microsoft Learn, \u201cWin32_PerfRawData_PerfProc_Process Class &amp; WorkingSetPrivate / PrivateBytes Counters,\u201d Windows Performance Counters Documentation. Available: <font face="CourierNew" size="7.2">https://learn.microsoft.com/en-us/windows/win32/api/winbase/</font>.',
        '[12] Microsoft Learn, \u201cUpdateLayeredWindow function (winuser.h) and Layered Windows,\u201d Win32 User Interface Documentation. Available: <font face="CourierNew" size="7.2">https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-updatelayeredwindow</font>.',
        '[13] Apple Developer / Darwin XNU, \u201cproc_pid_rusage (RUSAGE_INFO_V2), PROC_PIDTASKINFO, and PROC_PIDLISTFDS,\u201d <font face="CourierNew" size="7.2">&lt;sys/resource.h&gt;</font> and <font face="CourierNew" size="7.2">&lt;sys/proc_info.h&gt;</font>.',
        '[14] Skive Repository, \u201cBenchmark Methodology, Scripts, and Raw Telemetry (schema v1),\u201d <font face="CourierNew" size="7.2">benchmarks/METHODOLOGY.md</font>, <font face="CourierNew" size="7.2">bench-windows.ps1</font>, and <font face="CourierNew" size="7.2">bench-macos.sh</font>.',
    ]
    for r in refs:
        refs_block.append(para(r, s["ref_item"]))
    story.append(KeepTogether(refs_block))

    return story


# ---------------------------------------------------------------------------
# PDF Verification (--verify)
# ---------------------------------------------------------------------------
def verify_pdf(pdf_path: Path, render_dir: Path | None = None) -> dict[str, Any]:
    import pdfplumber
    import pypdf
    import pypdfium2 as pdfium
    from PIL import Image, ImageChops

    reader = pypdf.PdfReader(str(pdf_path))
    meta = dict(reader.metadata or {})
    page_count = len(reader.pages)

    # Collect embedded/base font names across all pages
    fonts: set[str] = set()
    for page in reader.pages:
        res = page.get("/Resources")
        if res and "/Font" in res:
            fdict = res["/Font"].get_object()
            for _, fref in fdict.items():
                fobj = fref.get_object()
                bf = fobj.get("/BaseFont")
                if bf:
                    fonts.add(str(bf).lstrip("/"))

    # Verify bookmarks/outline exist
    outline_count = 0
    try:
        outline = reader.outline
        def count_outline(items):
            n = 0
            for it in items:
                if isinstance(it, list):
                    n += count_outline(it)
                else:
                    n += 1
            return n
        outline_count = count_outline(outline)
    except Exception:
        outline_count = 0

    # Check every page has non-empty text via pdfplumber
    blank_pages: list[int] = []
    with pdfplumber.open(str(pdf_path)) as pdf:
        for i, p in enumerate(pdf.pages, start=1):
            txt = (p.extract_text() or "").strip()
            if not txt:
                blank_pages.append(i)

    # Render every page at 150 DPI via pypdfium2 and assert exact grayscale R==G==B
    rendered_files: list[str] = []
    max_channel_delta = 0
    if render_dir is not None:
        render_dir.mkdir(parents=True, exist_ok=True)
        # Clear stale page PNGs from prior dry runs
        for old in render_dir.glob("page-*.png"):
            old.unlink()

    doc = pdfium.PdfDocument(str(pdf_path))
    scale = 150.0 / 72.0
    for idx in range(len(doc)):
        page = doc[idx]
        bitmap = page.render(scale=scale)
        img = bitmap.to_pil().convert("RGB")
        r, g, b = img.split()
        d_rg = ImageChops.difference(r, g).getextrema()[1]
        d_gb = ImageChops.difference(g, b).getextrema()[1]
        d_rb = ImageChops.difference(r, b).getextrema()[1]
        page_max = max(d_rg, d_gb, d_rb)
        if page_max > max_channel_delta:
            max_channel_delta = page_max
        if render_dir is not None:
            out_png = render_dir / f"page-{idx + 1:02d}.png"
            img.save(str(out_png), format="PNG")
            rendered_files.append(str(out_png))
    doc.close()

    font_list = sorted(fonts)
    has_times = any("TimesNewRoman" in f for f in font_list)
    has_courier = any("CourierNew" in f for f in font_list)
    mono_pass = max_channel_delta == 0

    result = {
        "pdf": str(pdf_path),
        "page_count": page_count,
        "bytes": pdf_path.stat().st_size,
        "sha256": sha256_file(pdf_path),
        "metadata": {k: str(v) for k, v in meta.items()},
        "fonts": font_list,
        "has_times_new_roman": has_times,
        "has_courier_new": has_courier,
        "outline_entries": outline_count,
        "blank_pages": blank_pages,
        "max_channel_delta": int(max_channel_delta),
        "monochrome_pass": mono_pass,
        "rendered_files": rendered_files,
    }
    return result


# ---------------------------------------------------------------------------
# Entry Point
# ---------------------------------------------------------------------------
def main() -> int:
    script_dir = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Build Skive v0.4.0 monochrome Times New Roman benchmark technical report PDF."
    )
    parser.add_argument(
        "--win-json",
        type=Path,
        default=script_dir / "results-windows-x64.json",
        help="Path to Windows x64 benchmark JSON (required).",
    )
    parser.add_argument(
        "--macos-json",
        type=Path,
        default=None,
        help="Optional path to macOS Apple Silicon benchmark JSON (auto-detected if present).",
    )
    parser.add_argument(
        "--macos-targets",
        type=Path,
        default=script_dir / "bench-targets-macos.json",
        help="Path to static macOS target manifest JSON.",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=script_dir / "Skive-v0.4.0-Benchmark-Methodology.pdf",
        help="Output PDF path.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify metadata, fonts, non-blank pages, and 100%% monochrome pixel purity.",
    )
    parser.add_argument(
        "--render-dir",
        type=Path,
        default=None,
        help="Directory to write 150 DPI rendered PNG pages during --verify.",
    )
    args = parser.parse_args()

    win_json_path: Path = args.win_json
    if not win_json_path.is_file():
        print(f"error: Windows JSON not found: {win_json_path}", file=sys.stderr)
        return 1

    macos_json_path: Path | None = args.macos_json
    if macos_json_path is None:
        auto_mac = script_dir / "results-macos-arm64.json"
        if auto_mac.is_file():
            macos_json_path = auto_mac
    elif not macos_json_path.is_file():
        print(f"error: specified macOS JSON not found: {macos_json_path}", file=sys.stderr)
        return 1

    win_data = json.loads(win_json_path.read_text(encoding="utf-8-sig"))
    win_sha = sha256_file(win_json_path)

    macos_data: dict[str, Any] | None = None
    macos_sha: str | None = None
    if macos_json_path is not None:
        macos_data = json.loads(macos_json_path.read_text(encoding="utf-8-sig"))
        macos_sha = sha256_file(macos_json_path)

    macos_targets_cfg: dict[str, Any] = {"targets": []}
    if args.macos_targets.is_file():
        macos_targets_cfg = json.loads(args.macos_targets.read_text(encoding="utf-8-sig"))

    register_fonts()
    styles = build_styles()

    out_path: Path = args.out
    out_path.parent.mkdir(parents=True, exist_ok=True)

    doc = ReportDocTemplate(
        str(out_path),
        pagesize=letter,
        title="Skive v0.4.0 Cross-Platform Hardware Footprint & Telemetry Study",
        author="Skive Engineering",
        subject="Controlled cold-idle hardware benchmarks for AI usage monitors",
        keywords="Skive, v0.4.0, benchmark, Windows, macOS, Zero-WARP, memory, telemetry, SKV-TR-2026-04",
        creator="build_methodology_pdf.py (ReportLab)",
    )
    story = build_story(win_data, win_sha, macos_targets_cfg, macos_data, macos_sha, styles)
    doc.build(story, canvasmaker=NumberedCanvas)

    if args.verify:
        summary = verify_pdf(out_path, render_dir=args.render_dir)
        print(json.dumps(summary, indent=2))
        ok = (
            summary["monochrome_pass"]
            and summary["has_times_new_roman"]
            and summary["has_courier_new"]
            and not summary["blank_pages"]
            and summary["outline_entries"] >= 8
        )
        return 0 if ok else 2

    print(
        json.dumps(
            {
                "pdf": str(out_path),
                "bytes": out_path.stat().st_size,
                "sha256": sha256_file(out_path),
                "macos_included": macos_data is not None,
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
