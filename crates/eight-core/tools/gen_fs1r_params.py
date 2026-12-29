#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Zerosize Audio
# SPDX-License-Identifier: GPL-3.0-only
"""Write src/fs1r_params/table.rs, the list of every FS1R parameter, from FSVR's editor data.

Run it from the repository root after FSVR changes, then run rustfmt on the table.
"""

import collections
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[3]
SKIN = ROOT / "vendor/FSVR/plugin/skin"
RAW = ROOT / "vendor/FSVR/plugin/generated/parameterDescriptions_fs1r.json"
OUT = ROOT / "crates/eight-core/src/fs1r_params/table.rs"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


ADDR = load(SKIN / "data/fs1r_sysex.json")
INFO = {p["id"]: p for p in load(SKIN / "params.json")}
VALUES = load(SKIN / "data/fx_values.json")
WIDGETS = load(SKIN / "views/fx_numbers.json")["widgets"]

lists = {}


def names(values):
    """The Rust name of a shared list of value names."""
    values = tuple(values)
    if not values:
        return "&[]"
    return lists.setdefault(values, f"&N{len(lists)}")


def text(s):
    return json.dumps(s, ensure_ascii=False)


def place(address):
    high, mid, low = address
    offset = mid * 128 + low
    if high == 0x00:
        return "System", offset
    if high == 0x10:
        return "Performance", offset
    if high == 0x30:
        return "Part", low
    if high == 0x40:
        return "Voice", offset
    if high == 0x60 and mid == 0:
        return "Operator", low
    return None  # another part's or operator's copy


SYSTEM = [
    ("RECEIVE & TRANSMIT", r"sys\.(rx_|tx_)"),
    ("CONTROL NUMBERS", r"sys\.cc_"),
    ("PLAY KEYS", r"sys\.play"),
    ("DEVICE", r"sys\.(dump|device|memory|lcd)"),
    ("MASTER", r"sys\."),
]
PART = [
    ("LFO", r"part\.lfo"),
    ("PITCH EG", r"part\.peg"),
    ("PORTAMENTO & BEND", r"part\.(porta|bend)"),
    ("LIMITS", r"part\.(note_low|note_high|vel_low|vel_high|expr_low|sustain)"),
    ("TONE", r"part\.(cutoff|resonance|attack|decay|release|formant|fm|filter)"),
    ("MIX", r"part\.(volume|pan|dry|var_send|rev_send|ins_sw|vn_balance|vel_)"),
    ("VOICE & CHANNEL", r"part\."),
]
VOICE = [
    ("LFO 1", r"voice\.lfo1"),
    ("LFO 2", r"voice\.lfo2"),
    ("PITCH EG", r"voice\.peg"),
    ("FILTER EG", r"voice\.filter\.eg"),
    ("FILTER", r"voice\.filter"),
    ("FORMANT CONTROL", r"voice\.formant_ctrl"),
    ("FM CONTROL", r"voice\.fm_ctrl"),
    ("FSEQ SWITCHES", r".*fseq_sw"),
    ("LEVEL CORRECTION", r".*carrier_corr"),
    ("COMMON", r"voice\."),
]
OPERATOR = [
    ("FREQUENCY EG", r".*\.feg_"),
    ("AMPLITUDE EG", r".*\.eg_(l|t|h)"),
    ("LEVEL", r".*\.(level|ls_)"),
    ("SENSITIVITY", r".*\.(freq_bias|bw_bias|pitch_mod|freq_mod|freq_vel|amp_mod|amp_vel|eg_bias)"),
    ("OSCILLATOR", r".*"),
]


def section(id_):
    def first(rules):
        return next(title for title, rule in rules if re.match(rule, id_))

    if id_.startswith("sys."):
        return "System", first(SYSTEM)
    if id_.startswith("ctrl."):
        return "Controllers", f"CONTROLLER SET {id_.split('.')[1]}"
    if id_.startswith("perf."):
        return "Performance", "PERFORMANCE"
    if id_.startswith("fseq."):
        return "Performance", "FORMANT SEQUENCE"
    if id_.startswith("fx."):
        block = id_.split(".")[1]
        title = {"rev": "REVERB", "var": "VARIATION", "ins": "INSERTION", "eq": "MASTER EQ"}[block]
        return "Effects", title
    if id_.startswith("part."):
        return "Part", first(PART)
    if id_.startswith("voice.") or re.search(r"\.(fseq_sw|carrier_corr)", id_):
        return "Voice", first(VOICE)
    return ("Voiced" if ".v." in id_ else "Unvoiced"), first(OPERATOR)


def short_name(id_, name):
    name = re.sub(r"^P1 ", "", name)
    if re.match(r"op\.1\.", id_) and not re.search(r"fseq_sw|carrier_corr", id_):
        name = re.sub(r"^Op1U? ", "", name)
    name = re.sub(r"^VC\d ", "", name)
    name = re.sub(r" OP Att$", " Level Corr", name)
    if id_.startswith("fx."):
        name = re.sub(r"^(Reverb|Variation|Insertion) (?!Type|to )", "", name)
    return name


rows = []
for id_, spec in ADDR.items():
    where = place(spec["a"])
    if where is None:
        continue
    info = INFO[id_]
    block, offset = where
    scale = spec.get("x", 1)
    centre = spec.get("k", 0)
    labels = info.get("labels", []) if len(info.get("labels", [])) == info["steps"] + 1 else []
    codes = spec.get("raw", [])
    if codes:
        low, high = codes[0], codes[-1]
        if codes == list(range(low, high + 1)):
            codes = []
        centre = low
    else:
        low = round(info["min"] * scale) + centre
        high = round(info["max"] * scale) + centre
    page, title = section(id_)
    rows.append(
        dict(
            page=page,
            section=title,
            id=re.sub(r"\.p1$", "", re.sub(r"^op\.1\.(?!.*(fseq_sw|carrier_corr))", "op.", id_)),
            name=short_name(id_, info["name"]),
            block=block,
            offset=offset,
            shift=spec.get("s", 0),
            width=spec.get("w", 14 if spec.get("wide") else 7),
            wide=bool(spec.get("wide")),
            min=low,
            max=high,
            centre=centre,
            scale=scale,
            codes=codes,
            labels=names(labels),
        )
    )

PAGES = ["System", "Performance", "Controllers", "Effects", "Part", "Voice", "Voiced", "Unvoiced"]
ORDER = {}
for rules in (SYSTEM, PART, VOICE, OPERATOR):
    # The catch-all rule comes last, but its section is the one to read first.
    for i, (title, _) in enumerate([rules[-1], *rules[:-1]]):
        ORDER.setdefault(title, i)
for i, title in enumerate(["PERFORMANCE", "FORMANT SEQUENCE", "REVERB", "VARIATION", "INSERTION", "MASTER EQ"]):
    ORDER[title] = i
for i in range(1, 9):
    ORDER[f"CONTROLLER SET {i}"] = i
rows.sort(key=lambda r: (PAGES.index(r["page"]), ORDER[r["section"]], r["offset"], r["shift"]))

# ---- What each effect type calls its parameters ----
TYPES = {"rev": 17, "var": 29, "ins": 41}


def types_shown(condition, param):
    """The effect types a widget is shown for."""
    if condition is None:
        return set()
    if "any" in condition:
        return set().union(*(types_shown(c, param) for c in condition["any"]))
    if "all" in condition:
        sets = [types_shown(c, param) for c in condition["all"]]
        sets = [s for s in sets if s]
        return set.intersection(*sets) if sets else set()
    return {condition["equals"]} if condition.get("param") == param and "equals" in condition else set()


labels = {}
shown = {}
buttons = collections.defaultdict(dict)
for w in WIDGETS:
    if m := re.match(r"(rev|var|ins)_p(\d+)_label", w["name"]):
        kind, slot = m[1], int(m[2])
        for t in types_shown(w["showIf"], f"fx.{kind}.type"):
            labels[kind, t, slot] = (w["text"]["text"], w.get("tip"))
    elif m := re.match(r"fx\.(rev|var|ins)\.p(\d+)$", str(w.get("param"))):
        kind, slot = m[1], int(m[2])
        for t in types_shown(w["showIf"], f"fx.{kind}.type"):
            if w["type"] == "number":
                shown[kind, t, slot] = w
            elif w["type"] == "button":
                buttons[kind, t, slot][w["action"]["value"]] = w["text"]["text"]

fx = {kind: [[None] * 16 for _ in range(count)] for kind, count in TYPES.items()}
for (kind, t, slot), (label, tip) in labels.items():
    key = kind, t, slot
    if key in shown:
        w = shown[key]
        low, high = w["range"]
        show = w["valueText"]
        if "table" in show:
            values = VALUES[show["row"]][low - show["first"] : high - show["first"] + 1]
            assert len(values) == high - low + 1, key
            entry = (label, low, high, names(values))
        else:
            assert show["scale"] == 0.1, key
            entry = (label, low, high, "&[]")
    else:
        choice = buttons[key]
        low, high = min(choice), max(choice)
        assert sorted(choice) == list(range(low, high + 1)), (key, choice, tip)
        entry = (label, low, high, names(choice[i] for i in range(low, high + 1)))
    fx[kind][t][slot - 1] = entry
unlabelled = (set(shown) | set(buttons)) - set(labels)

out = [
    "// SPDX-FileCopyrightText: 2026 Zerosize Audio",
    "// SPDX-License-Identifier: GPL-3.0-only",
    "",
    "//! Generated by `tools/gen_fs1r_params.py` from FSVR's editor data. Do not edit by hand.",
    "",
    "use super::{Block, FxParam, Page, Param};",
    "",
]
body = [f"pub static PARAMS: [Param; {len(rows)}] = ["]
for r in rows:
    body.append(
        f"Param {{ page: Page::{r['page']}, section: {text(r['section'])}, id: {text(r['id'])}, "
        f"name: {text(r['name'])}, block: Block::{r['block']}, offset: {r['offset']}, "
        f"shift: {r['shift']}, width: {r['width']}, wide: {str(r['wide']).lower()}, "
        f"min: {r['min']}, max: {r['max']}, centre: {r['centre']}, scale: {r['scale']}, "
        f"codes: &{r['codes']}, labels: {r['labels']} }},"
    )
body.append("];")
for kind, title in (("rev", "REVERB"), ("var", "VARIATION"), ("ins", "INSERTION")):
    body += ["", f"pub static {title}_PARAMS: [[Option<FxParam>; 16]; {TYPES[kind]}] = ["]
    for slots in fx[kind]:
        body.append("[")
        for e in slots:
            body.append(
                "None,"
                if e is None
                else f"Some(FxParam {{ name: {text(e[0])}, min: {e[1]}, max: {e[2]}, labels: {e[3]} }}),"
            )
        body.append("],")
    body.append("];")
for values, name in lists.items():
    out.append(f"static {name[1:]}: [&str; {len(values)}] = [{', '.join(map(text, values))}];")
OUT.parent.mkdir(exist_ok=True)
OUT.write_text("\n".join(out + [""] + body) + "\n", encoding="utf-8")

# Every parameter FSVR's core knows has to be reachable through the table.
have = {(r["block"], r["offset"]) for r in rows}
raw = load(RAW)["parameters"]
missing = [p["name"] for p in raw if (w := place(p["address"])) and w not in have]
assert not missing, missing
print(f"{len(rows)} parameters, {len(lists)} value lists, {len(labels)} effect parameters by type")
print("effect controls without a label:", sorted(unlabelled))
