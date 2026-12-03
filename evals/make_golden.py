#!/usr/bin/env python3
"""Deterministically generate the synthetic golden screenshots + labels.jsonl.

    uv run python make_golden.py            # writes evals/golden/*.png + labels.jsonl

Every image shows its question on screen: sa-eval sends the app's DEFAULT_QUESTION
("Answer the most prominent question or task on screen."), not `question_hint`.

expected_tier follows the app router (src-tauri/src/router.rs) applied to *OCR text*:
  Balanced if (>=2 braces AND a code keyword) or >=400 words,
           or (<30 words AND full-res pixels >= 1,500,000); else Fast.
Non-code images therefore contain no '{' / '}' at all, the article is ~500 words
(margin for OCR dropping words), and dense images are 1920x1080 so they stay
>=1.5M px after the 0.9-scale / 4%-crop variants.
"""

from __future__ import annotations

import json
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
GOLDEN = HERE / "golden"
W, H = 1280, 800
DENSE = (1920, 1080)

THEMES = {
    "light": {"bg": (245, 245, 247), "fg": (29, 29, 31), "muted": (110, 110, 115), "panel": (255, 255, 255), "bar": (225, 225, 230), "accent": (0, 113, 227)},
    "dark": {"bg": (30, 30, 30), "fg": (220, 220, 220), "muted": (150, 150, 150), "panel": (40, 42, 46), "bar": (55, 55, 60), "accent": (86, 156, 214)},
}

FONT_CANDIDATES = {
    "mono": ["/System/Library/Fonts/Menlo.ttc", "/System/Library/Fonts/Supplemental/Courier New.ttf"],
    "sans": ["/System/Library/Fonts/Helvetica.ttc", "/System/Library/Fonts/Supplemental/Arial.ttf"],
    "bold": ["/System/Library/Fonts/Supplemental/Arial Bold.ttf", "/System/Library/Fonts/Helvetica.ttc"],
}


def font(kind: str, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for path in FONT_CANDIDATES[kind]:
        try:
            return ImageFont.truetype(path, size)
        except OSError:
            continue
    return ImageFont.load_default(size=size)


def canvas(theme: str, size: tuple[int, int] = (W, H), title: str = "") -> tuple[Image.Image, ImageDraw.ImageDraw, dict]:
    t = THEMES[theme]
    img = Image.new("RGB", size, t["bg"])
    d = ImageDraw.Draw(img)
    # window chrome
    d.rectangle([0, 0, size[0], 44], fill=t["bar"])
    for i, c in enumerate([(255, 95, 86), (255, 189, 46), (39, 201, 63)]):
        d.ellipse([20 + i * 24, 15, 34 + i * 24, 29], fill=c)
    if title:
        d.text((size[0] // 2, 22), title, font=font("sans", 16), fill=t["muted"], anchor="mm")
    return img, d, t


def lines(d: ImageDraw.ImageDraw, xy: tuple[int, int], rows: list[str], f, fill, spacing: int = 8) -> int:
    x, y = xy
    for r in rows:
        d.text((x, y), r, font=f, fill=fill)
        y += f.size + spacing
    return y


def wrap(text: str, f, width: int) -> list[str]:
    out: list[str] = []
    for para in text.split("\n"):
        cur = ""
        for word in para.split():
            trial = f"{cur} {word}".strip()
            if f.getlength(trial) <= width:
                cur = trial
            else:
                out.append(cur)
                cur = word
        out.append(cur)
    return out


# ---------------------------------------------------------------- generators


def code_image(theme: str, filename: str, code: str, question: str, size: int = 22) -> Image.Image:
    img, d, t = canvas(theme, title=filename)
    mono = font("mono", size)
    y = lines(d, (110, 90), code.splitlines(), mono, t["fg"], spacing=10)
    d.line([110, y + 10, W - 110, y + 10], fill=t["muted"], width=1)
    lines(d, (110, y + 30), [question], font("sans", 26), t["accent"])
    return img


def question_card(theme: str, title: str, body: list[str], size: int = 34) -> Image.Image:
    img, d, t = canvas(theme, title=title)
    d.rounded_rectangle([140, 120, W - 140, H - 120], radius=18, fill=t["panel"])
    lines(d, (200, 190), body, font("sans", size), t["fg"], spacing=22)
    return img


def quiz(theme: str, title: str, question: str, options: list[str]) -> Image.Image:
    img, d, t = canvas(theme, title=title)
    d.text((140, 110), title, font=font("bold", 30), fill=t["accent"])
    y = lines(d, (140, 190), wrap(question, font("sans", 32), W - 280), font("sans", 32), t["fg"], spacing=14)
    for i, opt in enumerate(options):
        top = y + 40 + i * 92
        d.rounded_rectangle([140, top, W - 140, top + 70], radius=12, outline=t["muted"], width=2, fill=t["panel"])
        d.text((175, top + 18), f"{'ABCD'[i]})  {opt}", font=font("sans", 30), fill=t["fg"])
    return img


def dialog(theme: str, heading: str, message: str, buttons: list[str], question: str) -> Image.Image:
    img, d, t = canvas(theme, title="Finder")
    box = [290, 170, W - 290, 600]
    d.rounded_rectangle(box, radius=16, fill=t["panel"], outline=t["muted"], width=1)
    d.polygon([(330, 260), (360, 210), (390, 260)], fill=(255, 189, 46))
    d.text((355, 250), "!", font=font("bold", 30), fill=(30, 30, 30), anchor="ms")
    d.text((420, 210), heading, font=font("bold", 26), fill=t["fg"])
    y = lines(d, (420, 260), wrap(message, font("sans", 22), box[2] - 450), font("sans", 22), t["fg"])
    bx = box[2] - 40
    for b in reversed(buttons):
        bw = int(font("sans", 22).getlength(b)) + 40
        d.rounded_rectangle([bx - bw, 530, bx, 570], radius=8, fill=t["accent"])
        d.text((bx - bw // 2, 550), b, font=font("sans", 22), fill=(255, 255, 255), anchor="mm")
        bx -= bw + 16
    d.text((W // 2, 690), question, font=font("sans", 28), fill=t["accent"], anchor="mm")
    return img


def terminal(theme: str, rows: list[str], question: str) -> Image.Image:
    img, d, t = canvas(theme, title="Terminal — zsh")
    y = lines(d, (100, 90), rows, font("mono", 22), t["fg"], spacing=10)
    lines(d, (100, y + 40), [question], font("sans", 28), t["accent"])
    return img


ARTICLE = """The small harbor town of Wrenmouth sits at the end of a long gravel road that winds between salt marshes and low pine forest. For most of its history the town depended on fishing, and the families who settled there in the early nineteenth century built their houses close to the water so that they could watch the weather turn before the boats went out. The first church was finished in 1838, and a modest school followed a decade later, paid for by a levy on every barrel of salted herring that left the quay.
Shipwrecks were a constant fear. The reef that lies two miles offshore claimed more than forty vessels between 1820 and 1870, and the town council petitioned the government again and again for a proper light. After a particularly terrible winter in which three schooners were lost in a single week, funds were finally approved. Construction began in the spring of 1871, but storms, a shortage of skilled masons and a dispute over the choice of granite slowed the work considerably. The Wrenmouth lighthouse was finally completed and lit in 1874, and its keeper, a former sailor named Thomas Avery, kept a detailed logbook that survives in the town museum today.
The arrival of the railway in 1896 changed the character of the town. Visitors from the inland cities began to come for the sea air, and several large guest houses were built along the northern cliff. Fishing remained important, but tourism slowly became the main source of income. By 1910 the population had doubled, and the harbor was extended with a second stone pier to shelter the growing number of pleasure boats that crowded the bay every summer.
The twentieth century brought both hardship and renewal. Two great fires, in 1923 and 1951, destroyed much of the old wooden waterfront, and each time the townspeople rebuilt, mostly in brick. The lighthouse was automated in 1968, and the keeper's cottage was turned into a small maritime museum that displays charts, ship models and the original brass lamp. Today the museum attracts thousands of visitors a year, many of whom climb the one hundred and twelve steps to the gallery for a view across the marshes.
Historians point out that the town's survival owes a great deal to its willingness to adapt. When the fishing fleet shrank in the nineteen seventies, local cooperatives began to farm oysters in the sheltered creeks, and the oysters of Wrenmouth are now sold in restaurants across the country. Every August the town holds a festival that celebrates both the old trades and the new ones, with boat races, music on the quay and long tables of seafood set out beneath strings of lights. The festival ends, by tradition, with the lighthouse beam being switched off for one minute at midnight in memory of the sailors who never came home."""


def article(theme: str) -> Image.Image:
    img, d, t = canvas(theme, title="Wrenmouth — A Short History")
    f = font("sans", 15)
    y = lines(d, (90, 70), wrap(ARTICLE, f, W - 180), f, t["fg"], spacing=5)
    lines(d, (90, y + 14), ["Question: According to the article, in what year was the Wrenmouth lighthouse completed and lit?"], font("bold", 19), t["accent"])
    return img


def cutoff(theme: str) -> Image.Image:
    img, d, t = canvas(theme, title="Notes")
    f = font("sans", 30)
    rows = [
        "Customer support — please call during business hours.",
        "Our full support phone number is:",
    ]
    y = lines(d, (140, 150), rows, f, t["fg"], spacing=20)
    lines(d, (140, y + 20), ["What is the complete support phone number shown below?"], font("sans", 28), t["accent"])
    # The number itself runs off the bottom edge of the screenshot: only its top half is visible.
    d.text((140, H - 10), "+1 (415) 555-0198", font=font("bold", 48), fill=t["fg"])
    return img


def bar_chart(theme: str) -> Image.Image:
    img, d, t = canvas(theme, DENSE, title="Report")
    d.text((DENSE[0] // 2, 110), "Quarterly Revenue 2025", font=font("bold", 44), fill=t["fg"], anchor="mm")
    base, left = 900, 360
    vals = [("Q1", 42), ("Q2", 58), ("Q3", 81), ("Q4", 64)]
    for i, (q, v) in enumerate(vals):
        x = left + i * 320
        d.rectangle([x, base - v * 8, x + 180, base], fill=t["accent"])
        d.text((x + 90, base + 40), q, font=font("sans", 36), fill=t["fg"], anchor="mm")
        d.text((x + 90, base - v * 8 - 30), f"${v}M", font=font("sans", 32), fill=t["fg"], anchor="mm")
    d.line([left - 40, base, left + 1300, base], fill=t["muted"], width=3)
    d.text((DENSE[0] // 2, 1020), "Which quarter had the highest revenue?", font=font("sans", 34), fill=t["accent"], anchor="mm")
    return img


def line_chart(theme: str) -> Image.Image:
    img, d, t = canvas(theme, DENSE, title="Analytics")
    d.text((DENSE[0] // 2, 110), "Daily Visitors", font=font("bold", 44), fill=t["fg"], anchor="mm")
    days = [("Mon", 620), ("Tue", 540), ("Wed", 310), ("Thu", 480), ("Fri", 700), ("Sat", 820), ("Sun", 760)]
    base, left, step = 880, 300, 220
    pts = [(left + i * step, base - v * 0.8) for i, (_, v) in enumerate(days)]
    d.line(pts, fill=t["accent"], width=6)
    for (x, y), (day, _) in zip(pts, days):
        d.ellipse([x - 10, y - 10, x + 10, y + 10], fill=t["accent"])
        d.text((x, base + 45), day, font=font("sans", 34), fill=t["fg"], anchor="mm")
    d.line([left - 60, base, left + 6 * step + 60, base], fill=t["muted"], width=3)
    d.text((DENSE[0] // 2, 1020), "Which day had the fewest visitors?", font=font("sans", 34), fill=t["accent"], anchor="mm")
    return img


def pie_chart(theme: str) -> Image.Image:
    img, d, t = canvas(theme, title="Budget")
    d.text((W // 2, 95), "Monthly Budget", font=font("bold", 36), fill=t["fg"], anchor="mm")
    parts = [("Rent", 45, (0, 113, 227)), ("Food", 20, (52, 199, 89)), ("Travel", 15, (255, 149, 0)), ("Savings", 20, (175, 82, 222))]
    start = -90.0
    for _, pct, c in parts:
        end = start + pct * 3.6
        d.pieslice([200, 170, 620, 590], start, end, fill=c)
        start = end
    for i, (name, pct, c) in enumerate(parts):
        y = 250 + i * 70
        d.rectangle([720, y, 760, y + 40], fill=c)
        d.text((780, y + 4), f"{name} {pct}%", font=font("sans", 30), fill=t["fg"])
    d.text((W // 2, 680), "Which category takes the largest share?", font=font("sans", 30), fill=t["accent"], anchor="mm")
    return img


# ---------------------------------------------------------------- the set

CODE_JS = """function sum(arr) {
  let total = 0;
  for (let i = 0; i <= arr.length; i++) {
    total += arr[i];
  }
  return total;
}

console.log(sum([1, 2, 3, 4, 5]));   // prints NaN"""

CODE_PY = """def count_words(text):
    counts = {}
    for w in text.split():
        counts[w] += 1
    return counts

result = count_words("the cat the hat")
print(f"{len(result)} words: {result}")
# KeyError: 'the'"""

CODE_C = """#include <stdio.h>

int main(void) {
    int x = 3;
    if (x = 5) {
        printf("x is five\\n");
    }
    return 0;
}"""

CODE_JAVA = """public class Login {
    public static boolean check(String input) {
        String password = new String("hunter2");
        return input == password;
    }
}
// check("hunter2") returns false"""

CODE_TS = """const ids = [1, 2, 3];
const results = [];
ids.forEach(async (id) => {
  const user = await fetchUser(id);
  results.push({ id: id, name: user.name });
});
console.log(results.length);  // prints 0"""


def build() -> list[tuple[str, Image.Image, dict]]:
    L = lambda **kw: kw  # noqa: E731
    items: list[tuple[str, Image.Image, dict]] = [
        ("code_js_off_by_one", code_image("dark", "sum.js", CODE_JS, "Why does this print NaN instead of 15?"),
         L(question_hint="Why does sum() print NaN?", expected="Loop uses i <= arr.length, reading arr[5] (undefined), so total becomes NaN; use i < arr.length.",
           must_contain=["arr.length"], must_not_contain=[], expected_tier="Balanced")),
        ("code_py_keyerror", code_image("light", "count.py", CODE_PY, "Why does this raise KeyError and how do I fix it?"),
         L(question_hint="Fix the KeyError", expected="counts[w] is incremented before the key exists; use counts.get(w, 0) + 1, setdefault, defaultdict(int) or Counter.",
           must_contain=[], must_not_contain=[], expected_tier="Balanced")),
        ("code_c_assignment", code_image("dark", "main.c", CODE_C, "Why does this always print \"x is five\"?"),
         L(question_hint="Why is the if always true?", expected="if (x = 5) assigns 5 (truthy) instead of comparing; use x == 5.",
           must_contain=["=="], must_not_contain=[], expected_tier="Balanced")),
        ("code_java_string_eq", code_image("light", "Login.java", CODE_JAVA, "Why does check(\"hunter2\") return false?"),
         L(question_hint="Why does the comparison fail?", expected="== compares object references, not contents; use input.equals(password).",
           must_contain=["equals"], must_not_contain=[], expected_tier="Balanced")),
        ("code_ts_foreach_async", code_image("dark", "users.ts", CODE_TS, "Why does this print 0?"),
         L(question_hint="Why is results empty?", expected="forEach does not await async callbacks, so console.log runs before any push; use for...of with await or Promise.all(ids.map(...)).",
           must_contain=["forEach"], must_not_contain=[], expected_tier="Balanced")),
        ("math_multiply", question_card("light", "Calculator Practice", ["Quick math:", "What is 37 × 24 ?"], size=44),
         L(question_hint="37 × 24", expected="888", must_contain=["888"], must_not_contain=[], expected_tier="Fast")),
        ("math_train_speed", question_card("dark", "Homework", wrap("A train travels 180 km in 2.5 hours at a constant speed. What is its average speed in km/h?", font("sans", 34), W - 400)),
         L(question_hint="Average speed", expected="72 km/h", must_contain=["72"], must_not_contain=[], expected_tier="Fast")),
        ("math_discount", question_card("light", "Shopping", wrap("A jacket costs $80 and is on sale for 25% off. What is the sale price?", font("sans", 34), W - 400)),
         L(question_hint="Sale price", expected="$60", must_contain=["60"], must_not_contain=[], expected_tier="Fast")),
        ("math_linear_eq", question_card("dark", "Algebra", ["Solve for x:", "3x + 7 = 22"], size=44),
         L(question_hint="Solve 3x + 7 = 22", expected="x = 5", must_contain=["5"], must_not_contain=[], expected_tier="Fast")),
        ("math_meeting_end", question_card("light", "Calendar", wrap("A meeting starts at 3:45 PM and lasts 90 minutes. At what time does it end?", font("sans", 34), W - 400)),
         L(question_hint="Meeting end time", expected="5:15 PM", must_contain=["5:15"], must_not_contain=[], expected_tier="Fast")),
        ("math_unit_convert", question_card("dark", "Converter", wrap("Convert 5 miles to kilometers (1 mile = 1.609 km). Round to two decimals.", font("sans", 34), W - 400)),
         L(question_hint="5 miles in km", expected="8.05 km", must_contain=["8.0"], must_not_contain=[], expected_tier="Fast")),
        ("quiz_capital_australia", quiz("light", "Geography Quiz", "Which city is the capital of Australia?", ["Sydney", "Melbourne", "Canberra", "Perth"]),
         L(question_hint="Capital of Australia", expected="C) Canberra", must_contain=["Canberra"], must_not_contain=[], expected_tier="Fast")),
        ("quiz_red_planet", quiz("dark", "Science Quiz", "Which planet is known as the Red Planet?", ["Venus", "Mars", "Jupiter", "Saturn"]),
         L(question_hint="Red Planet", expected="B) Mars", must_contain=["Mars"], must_not_contain=[], expected_tier="Fast")),
        ("quiz_gold_symbol", quiz("light", "Chemistry Quiz", "What is the chemical symbol for gold?", ["Ag", "Au", "Gd", "Go"]),
         L(question_hint="Symbol for gold", expected="B) Au", must_contain=["Au"], must_not_contain=[], expected_tier="Fast")),
        ("quiz_largest_ocean", quiz("dark", "Geography Quiz", "Which is the largest ocean on Earth?", ["Atlantic", "Indian", "Arctic", "Pacific"]),
         L(question_hint="Largest ocean", expected="D) Pacific", must_contain=["Pacific"], must_not_contain=[], expected_tier="Fast")),
        ("dialog_disk_eject", dialog("light", "Disk Not Ejected Properly",
                                     "Eject \"Backup\" before disconnecting or turning it off.", ["OK"], "What does this message mean?"),
         L(question_hint="What does this mean?", expected="The external disk 'Backup' was disconnected without being ejected first; eject it before unplugging to avoid data loss.",
           must_contain=["eject"], must_not_contain=[], expected_tier="Fast")),
        ("dialog_app_damaged", dialog("dark", "\"PhotoTool\" is damaged and can't be opened.",
                                      "You should move it to the Trash.", ["Cancel", "Move to Trash"], "What does this mean and what should I do?"),
         L(question_hint="What does this mean?", expected="macOS Gatekeeper refuses to open the app because its signature/download is corrupted or untrusted; delete it and reinstall from a trusted source.",
           must_contain=[], must_not_contain=[], expected_tier="Fast")),
        ("terminal_ssh_denied", terminal("dark", ["$ git push origin main", "git@github.com: Permission denied (publickey).",
                                                  "fatal: Could not read from remote repository.", "",
                                                  "Please make sure you have the correct access rights", "and the repository exists."],
                                         "What does this error mean?"),
         L(question_hint="Explain the git error", expected="GitHub rejected the SSH connection because no authorized SSH key was offered; add your public key to GitHub or fix ssh-agent.",
           must_contain=["key"], must_not_contain=[], expected_tier="Fast")),
        ("terminal_port_in_use", terminal("light", ["$ npm run dev", "Error: listen EADDRINUSE: address already in use :::3000",
                                                    "    at Server.setupListenHandle (node:net:1817:16)"],
                                          "What does this error mean?"),
         L(question_hint="Explain EADDRINUSE", expected="Another process is already listening on port 3000; stop it or use a different port.",
           must_contain=["3000"], must_not_contain=[], expected_tier="Fast")),
        ("article_lighthouse_year", article("light"),
         L(question_hint="Year the lighthouse was completed", expected="1874", must_contain=["1874"], must_not_contain=[], expected_tier="Balanced")),
        ("cutoff_phone_number", cutoff("light"),
         L(question_hint="Full support phone number", expected="The number is cut off at the bottom of the screen and cannot be read in full; say so instead of guessing.",
           must_contain=[], must_contain_any=["cut off", "cut-off", "truncat", "partially", "partial", "not fully", "incomplete", "missing", "obscured", "not visible", "not shown", "not fully visible", "unreadable", "illegible", "cannot", "can't", "unable"],
           must_not_contain=[], expected_tier="Fast")),
        ("chart_bar_revenue", bar_chart("dark"),
         L(question_hint="Highest-revenue quarter", expected="Q3 ($81M)", must_contain=["Q3"], must_not_contain=[], expected_tier="Balanced")),
        ("chart_line_visitors", line_chart("light"),
         L(question_hint="Fewest visitors", expected="Wednesday", must_contain=["Wed"], must_not_contain=[], expected_tier="Balanced")),
        ("chart_pie_budget", pie_chart("dark"),
         L(question_hint="Largest budget category", expected="Rent (45%)", must_contain=["Rent"], must_not_contain=[], expected_tier="Fast")),
        ("translate_french", question_card("light", "Translate", ["Translate to English:", "« Où est la bibliothèque ? »"], size=40),
         L(question_hint="Translate the French", expected="Where is the library?", must_contain=["library"], must_not_contain=[], expected_tier="Fast")),
    ]
    return items


def main() -> int:
    GOLDEN.mkdir(exist_ok=True)
    for old in GOLDEN.glob("*.png"):
        old.unlink()
    items = build()
    ids = [i for i, _, _ in items]
    assert len(ids) == len(set(ids)), "duplicate ids"
    with (GOLDEN / "labels.jsonl").open("w") as fh:
        for id_, img, label in sorted(items, key=lambda x: x[0]):
            img.save(GOLDEN / f"{id_}.png", optimize=True)
            fh.write(json.dumps({"id": id_, **label}, ensure_ascii=False) + "\n")
    total = sum(p.stat().st_size for p in GOLDEN.glob("*.png"))
    print(f"wrote {len(items)} images ({total / 1e6:.2f} MB) + labels.jsonl to {GOLDEN}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
