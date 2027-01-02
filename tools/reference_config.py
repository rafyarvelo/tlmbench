"""The `.tlmbench/` configuration page (docs/reference/config.md), read from the Rust types the core deserializes, so
it says exactly what the files may hold: each key's name as written (serde's `rename` and `rename_all`), its type, its
default (or that it is required) and its doc comment. A key with no doc comment is an error: document the field.

Used by tools/reference.py; `config()` returns the page and the list of undocumented keys.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXAMPLES = "examples/recordings/.tlmbench"

# serde `default = "…"` functions, as the value they give
DEFAULT_FNS = {"yes": "`true`", "one": "`1`", "default_group": '`"Checks"`', "user": '`"user"`'}

SCALARS = {
    "String": "text",
    "bool": "`true` or `false`",
    "f64": "number",
    "u8": "integer",
    "u32": "integer",
    "u64": "integer",
    "i64": "integer",
    "toml::Table": "table",
}
ZERO = {"text": '`""`', "`true` or `false`": "`false`", "number": "`0`", "integer": "`0`"}


# ---- reading Rust ----------------------------------------------------------------------------------------------------


def tokens(body: str) -> list[tuple[list[str], list[str], str]]:
    """Splits the inside of a struct or enum into its items: (doc lines, attributes, code), at top-level commas."""
    out, docs, attrs, code, depth, i = [], [], [], "", 0, 0
    while i < len(body):
        if body.startswith("//", i):
            end = body.find("\n", i)
            end = len(body) if end < 0 else end
            if depth > 0:
                code += body[i:end]  # kept for the variant's own fields, its brackets not counted
            elif body.startswith("///", i):
                docs.append(body[i + 3 : end].strip())
            i = end
            continue
        if body.startswith("#[", i) and depth == 0:
            j, d = i + 1, 0
            while True:
                d += {"[": 1, "]": -1}.get(body[j], 0)
                if d == 0:
                    break
                j += 1
            attrs.append(body[i + 2 : j])
            i = j + 1
            continue
        c = body[i]
        if c in "<[({":
            depth += 1
        elif c in ">])}":
            depth -= 1
        if c == "," and depth == 0:
            if code.strip():
                out.append((docs, attrs, code.strip()))
            docs, attrs, code = [], [], ""
        else:
            code += c
        i += 1
    if code.strip():
        out.append((docs, attrs, code.strip()))
    return out


def serde(attrs: list[str]) -> dict[str, str | bool]:
    """The `#[serde(…)]` options: `key = "value"` as text, a bare word as True."""
    opts: dict[str, str | bool] = {}
    for a in attrs:
        m = re.fullmatch(r"\s*serde\((.*)\)\s*", a, re.S)
        if not m:
            continue
        for k, v in re.findall(r'(\w+)(?:\s*=\s*"([^"]*)")?', m.group(1)):
            opts[k] = v if v else True
    return opts


class Item:
    def __init__(self, path: str, name: str):
        src = (ROOT / path).read_text(encoding="utf-8")
        m = re.search(rf"^[ \t]*(?:pub(?:\(crate\))?\s+)?(struct|enum)\s+{name}\b", src, re.M)
        if not m:
            raise SystemExit(f"reference: no struct or enum {name} in {path}")
        self.kind, self.name, self.path = m.group(1), name, path
        head = src[: m.start()].splitlines()
        docs, attrs = [], []
        while head and (head[-1].strip().startswith("///") or head[-1].strip().startswith("#[")):
            line = head.pop().strip()
            (docs if line.startswith("///") else attrs).insert(0, line[3:].strip() if line.startswith("///") else line[2:-1])
        self.doc, self.opts = " ".join(docs), serde(attrs)
        start = src.index("{", m.end())
        depth, j = 0, start
        while True:
            depth += {"{": 1, "}": -1}.get(src[j], 0)
            if depth == 0:
                break
            j += 1
        self.items = tokens(src[start + 1 : j])


def case(name: str, rule: str | bool | None) -> str:
    snake = re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
    return {"lowercase": name.lower(), "snake_case": snake, "kebab-case": snake.replace("_", "-")}.get(rule or "", name)


# ---- the page --------------------------------------------------------------------------------------------------------


class Page:
    def __init__(self) -> None:
        self.items: dict[str, Item] = {}
        self.missing: list[str] = []
        self.anchors: dict[str, str] = {}  # a type with its own table → its heading's anchor

    def item(self, path: str, name: str) -> Item:
        if name not in self.items:
            self.items[name] = Item(path, name)
        return self.items[name]

    def unit_values(self, it: Item) -> list[tuple[str, str, bool]]:
        """A plain enum's values as written: (value, doc, is the default)."""
        out = []
        for docs, attrs, code in it.items:
            v = serde(attrs).get("rename") or case(code, it.opts.get("rename_all"))
            out.append((f'`"{v}"`', " ".join(docs), any(a.strip() == "default" for a in attrs)))
        return out

    def ty(self, t: str, path: str) -> tuple[str, bool]:
        """A Rust type in words, and whether it is optional (`Option`)."""
        t = t.strip()
        if t not in SCALARS and "<" not in t:
            t = t.split("::")[-1]
        m = re.fullmatch(r"Option<(.+)>", t, re.S)
        if m:
            return self.ty(m.group(1), path)[0], True
        m = re.fullmatch(r"Vec<(.+)>", t)
        if m:
            inner = self.ty(m.group(1), path)[0]
            return f"list of {inner}", False
        m = re.fullmatch(r"BTreeMap<String,\s*(.+)>", t)
        if m:
            return f"table of {self.ty(m.group(1), path)[0]} by name", False
        m = re.fullmatch(r"\[(\w+);\s*(\d+)\]", t)
        if m:
            w = self.ty(m.group(1), path)[0]
            return f"[{', '.join([w] * int(m.group(2)))}]", False
        if t in SCALARS:
            return SCALARS[t], False
        if t in self.anchors:
            return f"[{self.anchors[t][0]}](#{self.anchors[t][1]})", False
        it = self.items.get(t) or self.find(t, path)
        if it.kind == "enum" and it.opts.get("untagged"):
            kinds = []
            for _, _, code in it.items:
                m = re.fullmatch(r"\w+\((.+)\)", code)
                kinds.append(self.ty(m.group(1), path)[0] if m else code)
            return " or ".join(kinds), False
        if it.kind == "enum" and not it.opts.get("tag"):
            vals = [v for v, _, _ in self.unit_values(it)]
            return (", ".join(vals[:-1]) + " or " + vals[-1]) if len(vals) > 1 else vals[0], False
        raise SystemExit(f"reference: {t} (in {path}) has no table on the config page")

    def find(self, name: str, path: str) -> Item:
        for p in [path, *{i.path for i in self.items.values()}]:
            try:
                return self.item(p, name)
            except SystemExit:
                continue
        raise SystemExit(f"reference: can't find the type {name}")

    def default(self, it: Item, field_opts: dict, t: str, words: str, optional: bool) -> str:
        d = field_opts.get("default")
        if isinstance(d, str):
            if d not in DEFAULT_FNS:
                raise SystemExit(f"reference: add serde default fn {d!r} ({it.path}) to DEFAULT_FNS in tools/reference_config.py")
            return DEFAULT_FNS[d]
        if not d and not it.opts.get("default") and not optional:
            return "required"
        if optional or words.startswith("list") or words.startswith("table"):
            return "—"
        t = re.sub(r"^Option<(.+)>$", r"\1", t.strip()).split("::")[-1]
        inner = None if t in SCALARS or not re.fullmatch(r"\w+", t) else self.find(t, it.path)
        if inner and inner.kind == "enum":
            if not inner.opts.get("tag"):
                dv = [v for v, _, isd in self.unit_values(inner) if isd]
                if dv:
                    return dv[0]
            else:
                for docs, attrs, code in inner.items:
                    if any(a.strip() == "default" for a in attrs):
                        return f'`{inner.opts["tag"]} = "{case(code.split()[0], inner.opts.get("rename_all"))}"`'
        return ZERO.get(words, "—")

    def fields(self, it: Item, skip: tuple[str, ...] = ()) -> list[tuple[str, str, str, str]]:
        """A struct's keys as rows: (key, type, default, what)."""
        rows = []
        for docs, attrs, code in it.items:
            m = re.fullmatch(r"(?:pub(?:\(crate\))?\s+)?(\w+)\s*:\s*(.+)", code, re.S)
            if not m:
                continue
            name, t = m.group(1), m.group(2)
            o = serde(attrs)
            if o.get("skip"):
                continue
            if o.get("flatten"):
                rows += self.fields(self.find(t.strip(), it.path))
                continue
            key = o.get("rename") or case(name, it.opts.get("rename_all"))
            if key in skip:
                continue
            words, optional = self.ty(t, it.path)
            what = plain(" ".join(docs))
            if not what:
                self.missing.append(f"{it.path}: {it.name}.{name}")
            rows.append((f"`{key}`", words, self.default(it, o, t, words, optional), what))
        return rows

    def table(self, rows: list[tuple[str, str, str, str]]) -> list[str]:
        esc = lambda s: s.replace("|", "\\|").replace("\n", " ")  # noqa: E731
        out = ["| Key | Type | Default | What |", "| --- | --- | --- | --- |"]
        out += [f"| {k} | {esc(t)} | {esc(d)} | {esc(w)} |" for k, t, d, w in rows]
        return out

    def tagged(self, it: Item) -> list[str]:
        """An enum written as a table with a tag key (`source = "field"`): a row per value, with the keys it takes."""
        tag = it.opts["tag"]
        out = [f"`{tag}` says which; the other keys depend on it.", "", f"| `{tag}` | Keys | What |", "| --- | --- | --- |"]
        for docs, attrs, code in it.items:
            m = re.fullmatch(r"(\w+)\s*(?:\{(.*)\})?", code, re.S)
            name, inner = m.group(1), m.group(2)
            v = case(name, it.opts.get("rename_all"))
            keys, notes = [], []
            if inner:
                sub = Item.__new__(Item)
                sub.kind, sub.name, sub.path, sub.doc, sub.opts, sub.items = "struct", f"{it.name}::{name}", it.path, "", {}, tokens(inner)
                for k, t, d, w in self.fields(sub):
                    keys.append(f"{k} ({t}{'' if d == 'required' else ', default ' + d if d != '—' else ', optional'})")
                    if w:
                        notes.append(f"{k}: {w}")
            what = plain(" ".join(docs))
            if not what:
                self.missing.append(f"{it.path}: {it.name}::{name}")
            text = " ".join([what, *notes]).replace("|", "\\|")
            out.append(f'| `"{v}"` | {", ".join(keys) or "—"} | {text} |')
        return out


# ---- reading TypeScript (layouts are read by the UI, not the core) -------------------------------------------------

UI = "app/ui/src"
TS_FILES = [f"{UI}/workspaces.ts", f"{UI}/stack.svelte.ts", f"{UI}/tablesum.ts"]
TS_SCALARS = {"string": "text", "number": "number", "boolean": "`true` or `false`"}


def ts_split(body: str, sep: str) -> list[str]:
    """`body` split at `sep` outside brackets and strings."""
    out, cur, depth, q = [], "", 0, None
    for c in body:
        if q:
            q = None if c == q else q
        elif c in "'\"`":
            q = c
        elif c in "<[({":
            depth += 1
        elif c in ">])}":
            depth -= 1
        if c == sep and depth == 0 and not q:
            out.append(cur)
            cur = ""
        else:
            cur += c
    return [*out, cur] if cur.strip() else out


def ts_members(body: str) -> list[tuple[str, bool, str, str]]:
    """An interface's or object type's members: (key, optional, type, doc)."""
    out, doc, i = [], "", 0
    body = re.sub(r"//[^\n]*", "", body)
    while i < len(body):
        if body.startswith("/**", i):
            end = body.index("*/", i)
            doc = " ".join(ln.strip().lstrip("*").strip() for ln in body[i + 3 : end].splitlines()).strip()
            i = end + 2
            continue
        m = re.compile(r"\s*(\w+)(\??)\s*:\s*").match(body, i)
        if not m:
            i += 1
            continue
        rest = ts_split(body[m.end() :], ";")
        t = rest[0] if rest else body[m.end() :]
        out.append((m.group(1), m.group(2) == "?", t.strip(), doc))
        doc, i = "", m.end() + len(t) + 1
    return out


class Ts:
    """The layout format's interfaces and type aliases, read from the UI's source."""

    def __init__(self) -> None:
        self.ifaces: dict[str, str] = {}
        self.aliases: dict[str, str] = {}
        for path in TS_FILES:
            src = (ROOT / path).read_text(encoding="utf-8")
            for m in re.finditer(r"^export interface (\w+) \{", src, re.M):
                depth, j = 0, m.end() - 1
                while True:
                    depth += {"{": 1, "}": -1}.get(src[j], 0)
                    if depth == 0:
                        break
                    j += 1
                self.ifaces[m.group(1)] = src[m.end() : j]
            for m in re.finditer(r"^export type (\w+) = ([^;]+);", src, re.M):
                self.aliases[m.group(1)] = m.group(2).strip()
        self.anchors: dict[str, tuple[str, str]] = {}
        self.missing: list[str] = []

    def ty(self, t: str) -> str:
        t = t.strip()
        if t in TS_SCALARS:
            return TS_SCALARS[t]
        if re.fullmatch(r"\d+", t):
            return f"`{t}`"
        raw = ts_split(t, "|")
        alts = [a for a in raw if a.strip() not in ("null", "undefined")]
        if len(alts) == 1 and len(raw) > 1:
            return self.ty(alts[0])
        if len(alts) > 1:
            vals = [self.ty(a) for a in alts]
            return ", ".join(vals[:-1]) + " or " + vals[-1]
        if re.fullmatch(r"'[^']*'", t):
            return f'`"{t[1:-1]}"`'
        if t.endswith("[]"):
            return f"list of {self.ty(t[:-2])}"
        m = re.fullmatch(r"(?:Partial<)?Record<(\w+),\s*(.+?)>>?", t)
        if m:
            by = "name" if m.group(1) == "string" else self.ty(m.group(1))
            return f"object of {self.ty(m.group(2))} by {by}"
        if t.startswith("[") and t.endswith("]"):
            return "[" + ", ".join(self.ty(x) for x in ts_split(t[1:-1], ",")) + "]"
        if t.startswith("{"):
            parts = []
            for k, opt, st, doc in ts_members(t[1:-1]):
                parts.append(f"`{k}` ({self.ty(st)}{', optional' if opt else ''})")
            return "object: " + ", ".join(parts)
        if t in self.anchors:
            return f"[{self.anchors[t][0]}](#{self.anchors[t][1]})"
        if t in self.aliases:
            return self.ty(self.aliases[t])
        raise SystemExit(f"reference: the layout type {t} has no table on the config page")

    def table(self, name: str) -> list[str]:
        rows = []
        for k, opt, t, doc in ts_members(self.ifaces[name]):
            if not doc:
                self.missing.append(f"{UI}: {name}.{k}")
            rows.append((f"`{k}`", self.ty(t), "—" if opt else "required", plain(doc)))
        return Page.table(None, rows)  # type: ignore[arg-type]


def plain(doc: str) -> str:
    """A doc comment without the project's own notes: `(owner, Dec 3)`, `(design: …)`, `(D-check-02)`."""
    return re.sub(r"\s*\((?:owner|design|D-[a-z]+-\d+|security review)[^()]*\)", "", doc)


def example(rel: str) -> list[str]:
    text = (ROOT / EXAMPLES / rel).read_text(encoding="utf-8").rstrip()
    return ["", f"From [`{EXAMPLES}/{rel}`](../../{EXAMPLES}/{rel}):", "", "```toml", text, "```"]


def config() -> tuple[str, list[str]]:
    p = Page()
    store, decode = "crates/store/src", "crates/decode/src"
    # the types that get a table of their own, by heading (anchors are GitHub's)
    for name, head in [  # in the order the page has them
        ("Check", "`[[check]]`"),
        ("Recipe", "`[[recipe]]`"),
        ("ChannelEntry", "`[channels.<name>]`"),
        ("Category", "`[[category]]`"),
        ("ImportProfile", "`[profile]`"),
        ("ColumnChoice", "`[[profile.columns]]`"),
        ("TimeChoice", "`time`"),
        ("RateChoice", "`rate`"),
        ("PrefixRule", "`prefix`"),
        ("TimeSpec", "`[time]`"),
        ("Field", "`[[fields]]`"),
        ("Bits", "`bits`"),
        ("Packets", "`[packets]`"),
        ("LengthField", "`length`"),
        ("IdField", "`id`"),
        ("PacketType", "`[[packet_types]]`"),
        ("WidgetInput", "`[[input]]`"),
        ("WidgetParam", "`[[param]]`"),
        ("EventRow", "`[[event]]`"),
    ]:
        slug = re.sub(r"[^a-z0-9 _-]", "", head.lower()).replace(" ", "-")
        n = sum(1 for _, a in p.anchors.values() if re.fullmatch(rf"{re.escape(slug)}(-\d+)?", a))
        p.anchors[name] = (head, slug if n == 0 else f"{slug}-{n}")

    def sub(name: str, path: str, intro: str = "") -> list[str]:
        it = p.item(path, name)
        head = p.anchors[name][0]
        body = p.tagged(it) if it.kind == "enum" else p.table(p.fields(it))
        return ["", f"### {head}", "", *([intro, ""] if intro else []), *body]

    def top(name: str, path: str) -> list[str]:
        return p.table(p.fields(p.item(path, name)))

    for path, names in [
        (f"{store}/checks_core.rs", ["Kind", "Severity", "Missing"]),
        (f"{decode}/descriptor.rs", ["Endian", "Counts", "Checksum", "Compression", "TimeUnit", "DType"]),
        (f"{decode}/profile.rs", ["ColumnKind"]),
        (f"{store}/config_core.rs", ["ChannelColor"]),
    ]:
        for n in names:
            p.item(path, n)

    L = [
        "# `.tlmbench/` configuration files",
        "",
        "Generated by `tools/reference.py` (`just reference`) from the Rust types the core reads them into. Do not edit; `just lint` fails when this page is out of date.",
        "",
        "A folder's `.tlmbench/` holds what a team shares about its recordings, one small file per object: TOML for files",
        "people edit, JSON for layouts. Every TOML file starts with `schema = 1`. Share in the app writes them (only the",
        "files that changed), and so does `tlmbench config export`; you can also write them by hand or have an agent write",
        "them. `tlmbench validate` checks a folder's files, and `tlmbench validate --sample <recording>` also checks that",
        "every recipe computes and every check can run on that recording. Expressions (a check's `expect` and `when`, a",
        "recipe's `expr`) use the [expression functions](expressions.md); the manual's [function reference](../manual/05-channels.md)",
        "says what each does. [Working with an agent](../developers/agents.md) has prompts that use this page.",
        "",
        "A key's type is how it is written in TOML. **required** keys must be there; a dash means the key is optional and",
        "absent by default.",
        "",
        "## `checks/<set>.toml`: a set of checks and rules",
        "",
        "One set per file. A check says what should hold (`expect`), optionally only while something else holds (`when`);",
        "a rule marks where its `expect` holds as events. `tlmbench check` and the app run them; the manual's",
        "[Rules and checks](../manual/08-rules-and-checks.md) chapter explains them.",
        "",
        *top("CheckSet", f"{store}/checks_core.rs"),
        *sub("Check", f"{store}/checks_core.rs"),
        *example("checks/flight-acceptance.toml"),
        "",
        "## `recipes/<name>.toml`: derived channels",
        "",
        "A recipe is a named expression over a file's channels; it can use other recipes by name.",
        "",
        *top("File", "crates/expr/src/recipe.rs"),
        *sub("Recipe", "crates/expr/src/recipe.rs"),
        *example("recipes/power.toml"),
        "",
        "## `channels.toml`: units, limits, labels and looks by channel name",
        "",
        "Unknown keys are refused. What the data means (unit, decimals, labels, limits) is the folder's and wins over a",
        "person's own settings; how it looks (colour, line) is theirs, the folder's being the default.",
        "",
        *top("ChannelsFile", f"{store}/config_core.rs"),
        *sub("ChannelEntry", f"{store}/config_core.rs"),
        *example("channels.toml"),
        "",
        "## `plugin-settings/<plugin>.toml`: a plugin's settings",
        "",
        "The settings one plugin asks for, as the folder shares them. Values only: never a file or where one is, nor a",
        "setting its plugin calls personal. The manual's [Settings a folder shares for a plugin](../manual/11-sharing.md#settings-a-folder-shares-for-a-plugin)",
        "says which value wins; `tlmbench plugins` names each plugin and `tlmbench plugins --check <plugin.wasm>` its keys.",
        "",
        *top("PluginSettings", "crates/decode/src/plugin_settings.rs"),
        "",
        "## `categories.toml`: event categories",
        "",
        *top("CategoryFile", f"{store}/config_core.rs"),
        *sub("Category", f"{store}/config_core.rs"),
        "",
        "## `alignment.toml`: how a new pair of the folder's files lines up",
        "",
        *top("AlignmentFile", f"{store}/config_core.rs"),
        "",
        "## `profiles/<name>.toml`: how a CSV, HDF5 or MAT file is read",
        "",
        "An import profile belongs to a header: the files whose column (or array) names are exactly `header`, in any",
        "order, open with it. `tlmbench inspect <file>` prints a file's names as the profile needs them, and the import",
        "dialog writes profiles for you.",
        "",
        *top("ProfileFile", f"{store}/config.rs"),
        *sub("ImportProfile", f"{decode}/profile.rs"),
        *sub("ColumnChoice", f"{decode}/profile.rs"),
        *sub("TimeChoice", f"{decode}/profile.rs", 'Written inline: `time = { type = "column", name = "t", unit = "ms" }`.'),
        *sub("RateChoice", f"{decode}/profile.rs", 'Written inline: `rate = { type = "resample", hz = 100.0 }`.'),
        *sub("PrefixRule", f"{decode}/profile.rs", 'Written inline: `prefix = { type = "separator" }`.'),
        "",
        "## `decoders/<name>.toml`: a binary record or packet layout",
        "",
        "A descriptor decodes fixed-width records (or packets of them), from a file or a live stream. Unknown keys are",
        "refused. [File formats](../developers/formats.md#descriptors) has a worked example and how live streams use it.",
        "",
        *top("Descriptor", f"{decode}/descriptor.rs"),
        *sub("TimeSpec", f"{decode}/descriptor.rs"),
        *sub("Field", f"{decode}/descriptor.rs"),
        *sub("Bits", f"{decode}/descriptor.rs"),
        *sub("Packets", f"{decode}/descriptor.rs"),
        *sub("LengthField", f"{decode}/descriptor.rs"),
        *sub("IdField", f"{decode}/descriptor.rs"),
        *sub("PacketType", f"{decode}/descriptor.rs"),
        "",
        "## `widgets/<id>/widget.toml`: a widget of the folder's own",
        "",
        "The widget's files sit beside it: its SVG, or its `widget.js` for a code widget, which runs only after the",
        "trust prompt. The manual's [Widgets and gauges](../manual/09-widgets-and-gauges.md) chapter explains both kinds.",
        "",
        *top("WidgetFile", f"{store}/config_core.rs"),
        *sub("WidgetInput", f"{store}/config_core.rs"),
        *sub("WidgetParam", f"{store}/config_core.rs"),
        *example("widgets/level-bar/widget.toml"),
        "",
        "## `events/<recording>.toml`: events added to a recording",
        "",
        *top("EventFile", f"{store}/config_core.rs"),
        *sub("EventRow", f"{store}/config_core.rs"),
        "",
        "## `timemaps/<pair>.toml`: how a pair of files lines up",
        "",
        "Written by Share from the Alignment section; it is rarely written by hand.",
        "",
        *top("TimeMapFile", f"{store}/config_core.rs"),
        "",
        *layouts(p),
        "",
        "## Also in `.tlmbench/`",
        "",
        "- `icons/<name>.svg`: icons that categories and widgets name; an SVG that uses `currentColor`.",
        "- `plugins/<name>.wasm`: sandboxed plugins (never native ones); see [Plugins](../developers/plugins.md).",
    ]
    return "\n".join(L) + "\n", p.missing


def layouts(p: Page) -> list[str]:
    """The `views/*.tlmview.json` section, from the UI's own types (`app/ui/src/workspaces.ts`), so it can't drift."""
    ts = Ts()
    heads = [("Workspace", None), ("WsPane", "`panes`"), ("AxisSettings", "`axis`"), ("WidgetCfg", "`widgets`"),
             ("TileStat", "`tileStat`"), ("CheckTile", "`checkTiles`"), ("TableSum", "`sum`"), ("WsSpec", "`spec`"),
             ("SavedAlign", "`files[].align`")]
    for name, head in heads[1:]:
        slug = re.sub(r"[^a-z0-9 _-]", "", head.lower()).replace(" ", "-")
        n = sum(1 for _, a in p.anchors.values() if re.fullmatch(rf"{re.escape(slug)}(-\d+)?", a))
        ts.anchors[name] = (head, slug if n == 0 else f"{slug}-{n}")
    rel = "views/flight-review.tlmview.json"
    out = [
        "",
        "## `views/<name>.tlmview.json`: a shared layout",
        "",
        "JSON, not TOML. A layout names its channels instead of numbering them, so it fits any recording that has them;",
        "the panes it names that a file lacks open empty, and `tlmbench validate --sample <recording>` notes them (a",
        "folder can hold layouts for other recordings). The app writes one when a layout is shared, and what it leaves out",
        "is the default: a pane with only `channels` is a chart that fits its data. A view of several files also names",
        "them (`files`) and its time range (`view`). Read by the app's interface, not the core; this section is",
        "generated from `app/ui/src/workspaces.ts`.",
        "",
        *ts.table("Workspace"),
    ]
    for name, head in heads[1:]:
        out += ["", f"### {head}", "", *ts.table(name)]
    text = (ROOT / EXAMPLES / rel).read_text(encoding="utf-8").rstrip()
    out += ["", f"From [`{EXAMPLES}/{rel}`](../../{EXAMPLES}/{rel}):", "", "```json", text, "```"]
    p.missing += ts.missing
    return out
