#!/usr/bin/env python3
"""Portable filesystem-based agent memory harness (Python stdlib only).

Implements the tool harness and taxonomy diagnostics formalized in:
"Filesystem-Based Memory for LLM Agents: Organization, Evolution, and Sustainability"
(Zhou et al., arXiv:2607.26637, 2026).

Commands:
  survey   Show directory tree with sizes and one-line frontmatter descriptions.
  toc      Show Markdown heading outline and line ranges for a memory file.
  section  Read a specific section by heading path ("# H1 > ## H2").
  grep     Line-level regex search across memory files (frontmatter + body).
  search   Ranked BM25 whole-file keyword search over memory files.
  create   Create a new memory file with validated YAML frontmatter.
  rename   Move/rename a file or folder and update frontmatter + cross-references.
  check    Audit frontmatter, broken links, staleness, outcome gating, and B1-B4 metrics.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import math
import os
import re
import shutil
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

VALID_TYPES = {"fact", "decision", "note", "skill", "episode", "index"}
VALID_STATUSES = {"active", "superseded", "archived"}
KEBAB_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
ISO_DATE_RE = re.compile(r"\b\d{4}-\d{2}-\d{2}\b")
RELATIVE_TIME_RE = re.compile(
    r"\b(yesterday|tomorrow|last week|next week|last month|earlier today|two days ago|a few days ago)\b",
    re.IGNORECASE,
)
WORD_RE = re.compile(r"[a-z0-9][a-z0-9_-]{1,}")
STOPWORDS = {
    "the", "and", "for", "that", "this", "with", "from", "are", "was", "were",
    "have", "has", "had", "not", "but", "you", "your", "can", "will", "into",
    "about", "more", "when", "what", "where", "which", "who", "how", "use",
    "used", "using", "all", "any", "one", "two", "see", "file", "files", "also",
    "than", "then", "them", "they", "their", "there", "here", "only", "does",
    "should", "must", "may", "each", "other", "such", "been", "being", "its",
}


def default_memory_root() -> Path:
    """Resolve the memory store root relative to this script (<root>/_tools/mem.py)."""
    script_dir = Path(__file__).resolve().parent
    if script_dir.name == "_tools":
        return script_dir.parent
    return Path.cwd() / ".memory"


def memory_label(root: Path) -> str:
    cfg = root / "_tools" / "config.json"
    if cfg.is_file():
        try:
            data = json.loads(cfg.read_text(encoding="utf-8"))
            lbl = str(data.get("memory_dir", "")).strip().replace("\\", "/").strip("/")
            if lbl:
                return lbl
        except Exception:
            pass
    return root.name


def rel_posix(path: Path, root: Path) -> str:
    return path.resolve().relative_to(root.resolve()).as_posix()


def display_path(path: Path, root: Path) -> str:
    lbl = memory_label(root)
    r = rel_posix(path, root)
    return lbl if r == "." else f"{lbl}/{r}"


def is_ignored_part(name: str, include_archive: bool = False) -> bool:
    if name.startswith("."):
        return True
    if name == "_archive" and include_archive:
        return False
    if name.startswith("_"):
        return True
    return False


def is_memory_file(path: Path, root: Path, include_archive: bool = False) -> bool:
    if not path.is_file() or path.suffix.lower() != ".md":
        return False
    rel = path.resolve().relative_to(root.resolve())
    if rel.as_posix().lower() == "readme.md":
        return False
    for part in rel.parts:
        if is_ignored_part(part, include_archive=include_archive):
            return False
    return True


def iter_memory_files(
    root: Path, subpath: Optional[str] = None, include_archive: bool = False
) -> List[Path]:
    base = resolve_subpath(root, subpath) if subpath else root
    if base.is_file():
        return [base] if is_memory_file(base, root, include_archive) else []
    results: List[Path] = []
    for dirpath, dirnames, filenames in os.walk(base):
        dirnames[:] = sorted(
            d for d in dirnames if not is_ignored_part(d, include_archive=include_archive)
        )
        for fn in sorted(filenames):
            p = Path(dirpath) / fn
            if is_memory_file(p, root, include_archive=include_archive):
                results.append(p)
    return results


def resolve_subpath(root: Path, raw: str) -> Path:
    cleaned = raw.strip().replace("\\", "/")
    lbl = memory_label(root)
    if cleaned in {lbl, root.name, ".", "./", "/"}:
        return root.resolve()
    for candidate in dict.fromkeys([lbl, root.name]):
        prefix = candidate + "/"
        if cleaned.startswith(prefix):
            cleaned = cleaned[len(prefix):]
            break
        if cleaned.startswith("/" + prefix):
            cleaned = cleaned[len(prefix) + 1:]
            break
    cleaned = cleaned.lstrip("/")
    target = (root / cleaned).resolve()
    try:
        target.relative_to(root.resolve())
    except ValueError as exc:
        raise SystemExit(f"Error: path escapes memory root: {raw}") from exc
    return target


@dataclass
class Frontmatter:
    present: bool = False
    end_line: int = 0  # 1-indexed line number of closing ---
    name: Optional[str] = None
    description: Optional[str] = None
    metadata: Dict[str, object] = field(default_factory=dict)
    raw_lines: List[str] = field(default_factory=list)
    errors: List[str] = field(default_factory=list)


def _strip_quotes(val: str) -> str:
    val = val.strip()
    if len(val) >= 2 and ((val[0] == val[-1] == '"') or (val[0] == val[-1] == "'")):
        return val[1:-1]
    return val


def parse_frontmatter(lines: List[str]) -> Frontmatter:
    fm = Frontmatter()
    if not lines or lines[0].strip() != "---":
        fm.errors.append("Missing YAML frontmatter starting on line 1 ('---').")
        return fm
    close_idx = None
    for i in range(1, len(lines)):
        if lines[i].strip() == "---":
            close_idx = i
            break
    if close_idx is None:
        fm.errors.append("Unclosed YAML frontmatter block (missing closing '---').")
        return fm

    fm.present = True
    fm.end_line = close_idx + 1  # 1-indexed
    fm.raw_lines = lines[1:close_idx]

    in_metadata = False
    in_sources = False
    sources_list: List[Dict[str, str]] = []
    current_source: Optional[Dict[str, str]] = None

    for raw in fm.raw_lines:
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        stripped = raw.strip()

        if indent == 0:
            in_metadata = False
            in_sources = False
            current_source = None
            if ":" not in stripped:
                continue
            k, v = stripped.split(":", 1)
            k = k.strip()
            v = v.strip()
            if k == "name":
                fm.name = _strip_quotes(v) if v else None
            elif k == "description":
                if v in {">", ">-", "|", "|-"}:
                    fm.errors.append("description must be a single line, not a multiline YAML block.")
                    fm.description = ""
                else:
                    fm.description = _strip_quotes(v) if v else ""
            elif k == "metadata":
                in_metadata = True
            else:
                fm.metadata[k] = _strip_quotes(v)
        elif in_metadata:
            if in_sources and stripped.startswith("-"):
                item_str = stripped[1:].strip()
                if item_str.startswith("{") and item_str.endswith("}"):
                    parsed: Dict[str, str] = {}
                    for pair in item_str[1:-1].split(","):
                        if ":" in pair:
                            pk, pv = pair.split(":", 1)
                            parsed[pk.strip()] = _strip_quotes(pv)
                    sources_list.append(parsed)
                    current_source = None
                elif ":" in item_str:
                    pk, pv = item_str.split(":", 1)
                    current_source = {pk.strip(): _strip_quotes(pv)}
                    sources_list.append(current_source)
                else:
                    sources_list.append({"ref": _strip_quotes(item_str)})
                    current_source = None
                continue
            if in_sources and current_source is not None and indent >= 4 and ":" in stripped:
                pk, pv = stripped.split(":", 1)
                current_source[pk.strip()] = _strip_quotes(pv)
                continue
            if ":" in stripped:
                in_sources = False
                current_source = None
                mk, mv = stripped.split(":", 1)
                mk = mk.strip()
                mv = mv.strip()
                if mk == "sources":
                    if mv.startswith("[") and mv.endswith("]"):
                        # Inline list of maps or strings
                        inner = mv[1:-1].strip()
                        if inner:
                            for m in re.finditer(r"\{([^}]+)\}", inner):
                                parsed = {}
                                for pair in m.group(1).split(","):
                                    if ":" in pair:
                                        pk, pv = pair.split(":", 1)
                                        parsed[pk.strip()] = _strip_quotes(pv)
                                sources_list.append(parsed)
                    else:
                        in_sources = True
                elif mv.startswith("[") and mv.endswith("]"):
                    items = [_strip_quotes(x) for x in mv[1:-1].split(",") if x.strip()]
                    fm.metadata[mk] = items
                else:
                    fm.metadata[mk] = _strip_quotes(mv)

    if sources_list:
        fm.metadata["sources"] = sources_list
    return fm


@dataclass
class HeadingNode:
    level: int
    title: str
    start_line: int  # 1-indexed
    end_line: int    # 1-indexed inclusive
    path_key: str    # e.g. "# Architecture > ## Auth"


def parse_headings(lines: List[str], body_start_line: int) -> List[HeadingNode]:
    """Extract Markdown headings outside fenced code blocks with line ranges."""
    raw_headings: List[Tuple[int, str, int]] = []
    in_fence = False
    fence_char = ""
    for idx in range(body_start_line - 1, len(lines)):
        line = lines[idx]
        s = line.lstrip()
        if s.startswith("```") or s.startswith("~~~"):
            ch = s[:3]
            if not in_fence:
                in_fence = True
                fence_char = ch
            elif s.startswith(fence_char):
                in_fence = False
            continue
        if in_fence:
            continue
        m = re.match(r"^(#{1,6})\s+(.+?)\s*#*\s*$", line)
        if m:
            raw_headings.append((len(m.group(1)), m.group(2).strip(), idx + 1))

    nodes: List[HeadingNode] = []
    stack: List[Tuple[int, str]] = []
    total_lines = len(lines)
    for i, (lvl, title, start_ln) in enumerate(raw_headings):
        while stack and stack[-1][0] >= lvl:
            stack.pop()
        stack.append((lvl, f"{'#' * lvl} {title}"))
        path_key = " > ".join(seg for _, seg in stack)
        end_ln = total_lines
        for j in range(i + 1, len(raw_headings)):
            if raw_headings[j][0] <= lvl:
                end_ln = raw_headings[j][2] - 1
                break
        nodes.append(HeadingNode(lvl, title, start_ln, end_ln, path_key))
    return nodes


def read_lines(path: Path) -> List[str]:
    return path.read_text(encoding="utf-8", errors="replace").splitlines()


def human_size(num_bytes: int) -> str:
    if num_bytes < 1024:
        return f"{num_bytes}B"
    return f"{num_bytes / 1024:.1f}KB"


# ---------------------------- Subcommands ----------------------------

def cmd_survey(args: argparse.Namespace, root: Path) -> int:
    base = resolve_subpath(root, args.subpath) if args.subpath else root
    if not base.exists():
        print(f"Path not found: {base}", file=sys.stderr)
        return 1

    if base.is_file():
        lines = read_lines(base)
        start = max(1, args.start_line or 1)
        end = len(lines) if (args.end_line is None or args.end_line == -1) else min(len(lines), args.end_line)
        print(f"# {display_path(base, root)} (L{start}-L{end} of {len(lines)})")
        for ln in range(start, end + 1):
            print(f"{ln:4d}: {lines[ln - 1]}")
        return 0

    all_files = iter_memory_files(root, args.subpath, include_archive=args.include_archive)
    if args.type:
        filtered = []
        for f in all_files:
            fm = parse_frontmatter(read_lines(f))
            if str(fm.metadata.get("type", "")).lower() == args.type.lower():
                filtered.append(f)
        all_files = filtered
    if args.status:
        filtered = []
        for f in all_files:
            fm = parse_frontmatter(read_lines(f))
            if str(fm.metadata.get("status", "active")).lower() == args.status.lower():
                filtered.append(f)
        all_files = filtered

    total_bytes = sum(f.stat().st_size for f in all_files)
    print(f"{display_path(base, root)}/ ({len(all_files)} files, {human_size(total_bytes)})")
    if not all_files:
        print("  (empty — add memory files organically as durable knowledge emerges)")
        return 0

    # Group files by relative directory
    dir_stats: Dict[Path, Tuple[int, int]] = defaultdict(lambda: (0, 0))
    for f in all_files:
        sz = f.stat().st_size
        cur = f.parent
        while True:
            c, b = dir_stats[cur]
            dir_stats[cur] = (c + 1, b + sz)
            if cur == base or cur == cur.parent:
                break
            cur = cur.parent

    def render_dir(cur: Path, depth: int) -> None:
        if depth > args.depth:
            return
        children_dirs = sorted(
            d for d in cur.iterdir()
            if d.is_dir() and not is_ignored_part(d.name, args.include_archive) and d in dir_stats
        )
        children_files = sorted(f for f in all_files if f.parent == cur)
        indent = "  " * depth
        for f in children_files:
            lines = read_lines(f)
            fm = parse_frontmatter(lines)
            sz = human_size(f.stat().st_size)
            mtype = fm.metadata.get("type", "?")
            status = fm.metadata.get("status", "active")
            updated = fm.metadata.get("updated", "")
            tag = f"{mtype}" if status == "active" else f"{mtype}/{status}"
            if updated:
                tag = f"{tag} | {updated}"
            if fm.present and fm.description:
                desc_part = f"[description: {fm.description}]"
            else:
                desc_part = "[!invalid-frontmatter]"
            print(f"{indent}{display_path(f, root)} ({sz}, {tag}) {desc_part}")
        for d in children_dirs:
            cnt, sz_b = dir_stats[d]
            suffix = " (deeper entries hidden; survey this folder to expand)" if depth == args.depth else ""
            print(f"{indent}{display_path(d, root)}/ ({cnt} files, {human_size(sz_b)}){suffix}")
            if depth < args.depth:
                render_dir(d, depth + 1)

    render_dir(base, 1)
    return 0


def cmd_toc(args: argparse.Namespace, root: Path) -> int:
    target = resolve_subpath(root, args.file)
    if not target.is_file():
        print(f"File not found: {args.file}", file=sys.stderr)
        return 1
    lines = read_lines(target)
    fm = parse_frontmatter(lines)
    body_start = (fm.end_line + 1) if fm.present else 1
    headings = parse_headings(lines, body_start)
    print(f"# TOC: {display_path(target, root)} ({len(lines)} lines)")
    if fm.present and fm.description:
        print(f"Description: {fm.description}")
    if not headings:
        print("  (no markdown headings)")
        return 0
    for h in headings:
        pad = "  " * (h.level - 1)
        print(f"{pad}{'#' * h.level} {h.title} [L{h.start_line}-L{h.end_line}]")
    return 0


def cmd_section(args: argparse.Namespace, root: Path) -> int:
    target = resolve_subpath(root, args.file)
    if not target.is_file():
        print(f"File not found: {args.file}", file=sys.stderr)
        return 1
    lines = read_lines(target)
    fm = parse_frontmatter(lines)
    body_start = (fm.end_line + 1) if fm.present else 1
    headings = parse_headings(lines, body_start)
    want = " > ".join(seg.strip() for seg in args.section_path.split(">"))
    match = None
    for h in headings:
        if h.path_key == want or h.path_key.lower() == want.lower():
            match = h
            break
    if match is None:
        # Also allow matching by heading title without # markers
        want_plain = re.sub(r"#+\s*", "", want).lower()
        for h in headings:
            plain = re.sub(r"#+\s*", "", h.path_key).lower()
            if plain == want_plain or h.title.lower() == want_plain:
                match = h
                break
    if match is None:
        print(f"Section not found: {args.section_path}", file=sys.stderr)
        print("Available sections:", file=sys.stderr)
        for h in headings:
            print(f"  {h.path_key}", file=sys.stderr)
        return 1
    print(f"# {display_path(target, root)} > {match.path_key} [L{match.start_line}-L{match.end_line}]")
    for ln in range(match.start_line, match.end_line + 1):
        print(f"{ln:4d}: {lines[ln - 1]}")
    return 0


def cmd_grep(args: argparse.Namespace, root: Path) -> int:
    flags = re.IGNORECASE if args.ignore_case else 0
    try:
        pattern = re.compile(args.pattern, flags)
    except re.error as exc:
        print(f"Invalid regex: {exc}", file=sys.stderr)
        return 1
    files = iter_memory_files(root, args.path, include_archive=args.include_archive)
    matches = 0
    truncated = False
    for f in files:
        lines = read_lines(f)
        if args.type:
            fm = parse_frontmatter(lines)
            if str(fm.metadata.get("type", "")).lower() != args.type.lower():
                continue
        dp = display_path(f, root)
        for idx, line in enumerate(lines, 1):
            if pattern.search(line):
                print(f"{dp}:L{idx}: {line}")
                matches += 1
                if matches >= args.max:
                    truncated = True
                    break
        if truncated:
            break
    if matches == 0:
        print("No matches found.")
    elif truncated:
        print(f"... truncated at {args.max} matches (raise --max or narrow --path).")
    return 0


def tokenize(text: str) -> List[str]:
    return [w for w in WORD_RE.findall(text.lower()) if w not in STOPWORDS]


def cmd_search(args: argparse.Namespace, root: Path) -> int:
    q_tokens = tokenize(args.query)
    if not q_tokens:
        print("Query has no searchable tokens.", file=sys.stderr)
        return 1
    files = iter_memory_files(root, args.path, include_archive=args.include_archive)
    docs = []
    for f in files:
        lines = read_lines(f)
        fm = parse_frontmatter(lines)
        if args.type and str(fm.metadata.get("type", "")).lower() != args.type.lower():
            continue
        dp = display_path(f, root)
        header_text = f"{dp} {fm.name or ''} {fm.description or ''}"
        body_text = "\n".join(lines[fm.end_line:] if fm.present else lines)
        # Boost filename + description 2x for routing accuracy
        tokens = tokenize(header_text) * 2 + tokenize(body_text)
        docs.append((f, dp, fm, lines, Counter(tokens), len(tokens)))

    if not docs:
        print("No memory files to search.")
        return 0

    n_docs = len(docs)
    avgdl = sum(d[5] for d in docs) / max(1, n_docs)
    df: Counter[str] = Counter()
    for _, _, _, _, tf, _ in docs:
        for tok in tf:
            df[tok] += 1

    k1, b = 1.5, 0.75
    scored = []
    for f, dp, fm, lines, tf, dl in docs:
        score = 0.0
        for qt in q_tokens:
            freq = tf.get(qt, 0)
            if freq == 0:
                continue
            idf = math.log(1.0 + (n_docs - df[qt] + 0.5) / (df[qt] + 0.5))
            score += idf * (freq * (k1 + 1.0)) / (freq + k1 * (1.0 - b + b * dl / max(1.0, avgdl)))
        if score > 0:
            # Find best matching line snippet
            best_ln, best_line, best_hits = 1, "", 0
            q_set = set(q_tokens)
            for idx, ln_text in enumerate(lines, 1):
                hits = sum(1 for tok in set(tokenize(ln_text)) if tok in q_set)
                if hits > best_hits:
                    best_hits, best_ln, best_line = hits, idx, ln_text.strip()
            scored.append((score, dp, fm, best_ln, best_line))

    scored.sort(key=lambda x: x[0], reverse=True)
    if not scored:
        print("No matching memory files found.")
        return 0
    for rank, (score, dp, fm, ln, snippet) in enumerate(scored[: args.top_k], 1):
        mtype = fm.metadata.get("type", "?")
        desc = fm.description or "(no description)"
        print(f"{rank}. [{score:.2f}] {dp} ({mtype}) — {desc}")
        if snippet:
            print(f"   L{ln}: {snippet[:140]}")
    return 0


def cmd_create(args: argparse.Namespace, root: Path) -> int:
    target = resolve_subpath(root, args.rel_path)
    if target.suffix.lower() != ".md":
        print("Error: memory file path must end with .md", file=sys.stderr)
        return 1
    stem = target.stem
    if not KEBAB_RE.match(stem):
        print(f"Error: filename stem '{stem}' must be kebab-case (lowercase letters, digits, hyphens).", file=sys.stderr)
        return 1
    if target.exists():
        print(f"Error: file already exists: {display_path(target, root)}", file=sys.stderr)
        return 1
    if args.type not in VALID_TYPES:
        print(f"Error: --type must be one of {sorted(VALID_TYPES)}", file=sys.stderr)
        return 1
    if "\n" in args.description or len(args.description.strip()) == 0:
        print("Error: --description must be a single non-empty line.", file=sys.stderr)
        return 1

    today = dt.date.today().isoformat()
    desc_clean = args.description.strip().replace('"', "'")
    fm_lines = [
        "---",
        f"name: {stem}",
        f'description: "{desc_clean}"',
        "metadata:",
        f"  type: {args.type}",
        f"  status: {args.status}",
        f"  updated: {today}",
    ]
    if args.scope:
        fm_lines.append(f'  scope: "{args.scope.strip()}"')
    fm_lines.append("---")

    body = ""
    if args.body_file:
        body = Path(args.body_file).read_text(encoding="utf-8")
    elif args.body:
        body = args.body
    else:
        heading = " ".join(w.capitalize() for w in stem.split("-"))
        body = f"# {heading}\n\n"

    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("\n".join(fm_lines) + "\n\n" + body.lstrip("\n"), encoding="utf-8")
    print(f"Created {display_path(target, root)}")
    return 0


def cmd_rename(args: argparse.Namespace, root: Path) -> int:
    old_p = resolve_subpath(root, args.old_path)
    new_p = resolve_subpath(root, args.new_path)
    if not old_p.exists():
        print(f"Error: source not found: {args.old_path}", file=sys.stderr)
        return 1
    if new_p.exists():
        print(f"Error: destination already exists: {args.new_path}", file=sys.stderr)
        return 1
    if old_p.is_file():
        if new_p.suffix.lower() != ".md":
            print("Error: renamed file must end with .md", file=sys.stderr)
            return 1
        if not KEBAB_RE.match(new_p.stem):
            print(f"Error: new filename stem '{new_p.stem}' must be kebab-case.", file=sys.stderr)
            return 1

    old_disp = display_path(old_p, root)
    new_disp = display_path(new_p, root)
    old_rel = rel_posix(old_p, root)
    new_rel = rel_posix(new_p, root)

    if args.dry_run:
        print(f"[dry-run] Move {old_disp} -> {new_disp}")
    else:
        new_p.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(old_p), str(new_p))
        if new_p.is_file():
            text = new_p.read_text(encoding="utf-8")
            updated = re.sub(
                r"(?m)^name:\s*.*$", f"name: {new_p.stem}", text, count=1
            )
            new_p.write_text(updated, encoding="utf-8")

    # Update cross-references across all memory files
    touched = []
    for f in iter_memory_files(root, include_archive=True):
        txt = f.read_text(encoding="utf-8", errors="replace")
        new_txt = txt.replace(old_disp, new_disp)
        if new_txt == txt and f"/{old_rel}" in txt:
            new_txt = txt.replace(f"/{old_rel}", f"/{new_rel}")
        if new_txt != txt:
            touched.append(display_path(f, root))
            if not args.dry_run:
                f.write_text(new_txt, encoding="utf-8")

    verb = "[dry-run] Would rename" if args.dry_run else "Renamed"
    print(f"{verb} {old_disp} -> {new_disp}")
    if touched:
        print(f"Updated cross-references in {len(touched)} file(s): {', '.join(touched)}")
    return 0


# ---------------- Health & Taxonomy Metrics (arXiv:2607.26637 §D.4) ----------------

def _tfidf_vectors(docs_tokens: List[List[str]]) -> List[Dict[str, float]]:
    n = len(docs_tokens)
    df: Counter[str] = Counter()
    for toks in docs_tokens:
        for t in set(toks):
            df[t] += 1
    vecs: List[Dict[str, float]] = []
    for toks in docs_tokens:
        tf = Counter(toks)
        vec: Dict[str, float] = {}
        norm_sq = 0.0
        for t, c in tf.items():
            w = (1.0 + math.log(c)) * (math.log((n + 1.0) / (df[t] + 1.0)) + 1.0)
            vec[t] = w
            norm_sq += w * w
        norm = math.sqrt(norm_sq) or 1.0
        vecs.append({t: w / norm for t, w in vec.items()})
    return vecs


def _cosine(a: Dict[str, float], b: Dict[str, float]) -> float:
    if not a or not b:
        return 0.0
    if len(a) > len(b):
        a, b = b, a
    return sum(v * b.get(k, 0.0) for k, v in a.items())


def _spearman(xs: Sequence[float], ys: Sequence[float]) -> Optional[float]:
    n = len(xs)
    if n < 3:
        return None

    def ranks(vals: Sequence[float]) -> List[float]:
        indexed = sorted(enumerate(vals), key=lambda p: p[1])
        r = [0.0] * n
        i = 0
        while i < n:
            j = i
            while j + 1 < n and indexed[j + 1][1] == indexed[i][1]:
                j += 1
            avg_r = (i + j) / 2.0 + 1.0
            for k in range(i, j + 1):
                r[indexed[k][0]] = avg_r
            i = j + 1
        return r

    rx, ry = ranks(xs), ranks(ys)
    mx, my = sum(rx) / n, sum(ry) / n
    num = sum((a - mx) * (b - my) for a, b in zip(rx, ry))
    dx = math.sqrt(sum((a - mx) ** 2 for a in rx))
    dy = math.sqrt(sum((b - my) ** 2 for b in ry))
    if dx == 0 or dy == 0:
        return None
    return num / (dx * dy)


def _tree_distance(p1: Tuple[str, ...], p2: Tuple[str, ...]) -> int:
    lca = 0
    for a, b in zip(p1, p2):
        if a == b:
            lca += 1
        else:
            break
    return (len(p1) - lca) + (len(p2) - lca)


def cmd_check(args: argparse.Namespace, root: Path) -> int:
    files = iter_memory_files(root, include_archive=False)
    errors: List[str] = []
    warnings: List[str] = []
    today = dt.date.today()

    # Track empty non-ignored directories
    for dirpath, dirnames, filenames in os.walk(root):
        p = Path(dirpath)
        if p == root:
            dirnames[:] = [d for d in dirnames if not is_ignored_part(d)]
            continue
        dirnames[:] = [d for d in dirnames if not is_ignored_part(d)]
        visible_files = [f for f in filenames if not is_ignored_part(f)]
        if not dirnames and not visible_files:
            warnings.append(f"Empty directory (violates P5 structural economy): {display_path(p, root)}/")

    file_headings: Dict[str, set] = {}
    parsed_files = []
    total_bytes = 0
    xref_count = 0

    for f in files:
        dp = display_path(f, root)
        sz = f.stat().st_size
        total_bytes += sz
        lines = read_lines(f)
        fm = parse_frontmatter(lines)
        body_start = (fm.end_line + 1) if fm.present else 1
        headings = parse_headings(lines, body_start)
        file_headings[dp] = {h.title.lower() for h in headings} | {h.path_key.lower() for h in headings}
        parsed_files.append((f, dp, lines, fm, headings, sz))

        # Frontmatter checks
        for err in fm.errors:
            errors.append(f"{dp}: {err}")
        if fm.present:
            if fm.name != f.stem:
                errors.append(f"{dp}: frontmatter name '{fm.name}' != filename stem '{f.stem}'.")
            if not KEBAB_RE.match(f.stem):
                errors.append(f"{dp}: filename stem '{f.stem}' is not kebab-case.")
            if not fm.description or not fm.description.strip():
                errors.append(f"{dp}: missing one-line frontmatter description.")
            elif len(fm.description) > 180:
                warnings.append(f"{dp}: description is {len(fm.description)} chars (>180); tighten or split file.")
            mtype = str(fm.metadata.get("type", "")).lower()
            if mtype not in VALID_TYPES:
                errors.append(f"{dp}: metadata.type '{mtype}' invalid (expected one of {sorted(VALID_TYPES)}).")
            status = str(fm.metadata.get("status", "active")).lower()
            if status not in VALID_STATUSES:
                warnings.append(f"{dp}: metadata.status '{status}' unusual (expected {sorted(VALID_STATUSES)}).")

            # Hard outcome-gating rule (arXiv:2607.26637 §A.5)
            if mtype == "skill":
                sources = fm.metadata.get("sources")
                if isinstance(sources, list) and sources:
                    outcomes = [str(s.get("outcome", "")).lower() for s in sources if isinstance(s, dict) and s.get("outcome")]
                    if outcomes and all(o == "failure" for o in outcomes):
                        errors.append(
                            f"{dp}: skill entry has ONLY failure outcomes (violates outcome-gating rule; convert to type: note or verify a success)."
                        )

            # Staleness check
            updated_raw = str(fm.metadata.get("updated", "")).strip()
            if status == "active" and updated_raw:
                try:
                    u_date = dt.date.fromisoformat(updated_raw[:10])
                    age = (today - u_date).days
                    if age > args.stale_days:
                        warnings.append(f"{dp}: active entry not updated in {age} days (last updated {updated_raw}).")
                except ValueError:
                    warnings.append(f"{dp}: invalid metadata.updated date '{updated_raw}' (use YYYY-MM-DD).")

        # Size & depth checks
        if sz > args.max_kb * 1024:
            warnings.append(f"{dp}: size {human_size(sz)} exceeds {args.max_kb}KB; consider splitting into topic files.")
        max_h = max((h.level for h in headings), default=0)
        if max_h >= 5:
            warnings.append(f"{dp}: heading depth reaches H{max_h}; consider promoting subsections into separate files.")

        # Temporal ambiguity check (active files only)
        if str(fm.metadata.get("status", "active")).lower() == "active":
            for ln_no in range(body_start, len(lines) + 1):
                line = lines[ln_no - 1]
                if RELATIVE_TIME_RE.search(line) and not ISO_DATE_RE.search(line):
                    warnings.append(f"{dp}:L{ln_no}: unanchored relative time reference; resolve to absolute YYYY-MM-DD.")
                    break  # max 1 warning per file

    # Cross-reference validation (matches "see .memory/...", "[.memory/...]", "(.memory/...)")
    lbl = memory_label(root)
    prefix_alts = "|".join(re.escape(p) for p in dict.fromkeys([lbl, root.name]))
    xref_re = re.compile(
        rf"(?:[Ss]ee\s+`?|[\[(])((?:{prefix_alts})/[A-Za-z0-9_./-]+\.md)(?:\s*>\s*([^\]`)\n]+))?"
    )
    for f, dp, lines, fm, headings, sz in parsed_files:
        for idx, line in enumerate(lines, 1):
            for m in xref_re.finditer(line):
                xref_count += 1
                ref_path_str = m.group(1)
                ref_sec = m.group(2).strip() if m.group(2) else None
                try:
                    ref_target = resolve_subpath(root, ref_path_str)
                except SystemExit:
                    errors.append(f"{dp}:L{idx}: cross-reference escapes root: {ref_path_str}")
                    continue
                if not ref_target.is_file():
                    errors.append(f"{dp}:L{idx}: broken cross-reference to missing file '{ref_path_str}'.")
                elif ref_sec:
                    target_dp = display_path(ref_target, root)
                    sec_plain = re.sub(r"#+\s*", "", ref_sec).strip().lower()
                    sec_full = " > ".join(s.strip() for s in ref_sec.split(">")).lower()
                    known = file_headings.get(target_dp, set())
                    if sec_plain not in known and sec_full not in known:
                        errors.append(f"{dp}:L{idx}: broken section reference '{ref_path_str} > {ref_sec}'.")

    # Compute arXiv:2607.26637 §D.4 Taxonomy Contract Metrics
    # Build combined tree: dirs -> files -> leaf sections
    units: List[Tuple[Tuple[str, ...], str, str]] = []  # (tree_path, parent_group, text)
    sibling_labels: Dict[Tuple[str, ...], List[Tuple[str, str]]] = defaultdict(list)
    children_map: Dict[Tuple[str, ...], set] = defaultdict(set)
    dirs_seen = set()

    for f, dp, lines, fm, headings, sz in parsed_files:
        rel_parts = f.resolve().relative_to(root.resolve()).parts
        for i in range(len(rel_parts) - 1):
            dirs_seen.add(rel_parts[: i + 1])
            parent = ("ROOT",) + rel_parts[:i]
            child = rel_parts[i]
            children_map[parent].add(child)
            sibling_labels[parent].append((child, child.replace("-", " ")))

        file_parent = ("ROOT",) + rel_parts[:-1]
        file_node = file_parent + (rel_parts[-1],)
        children_map[file_parent].add(rel_parts[-1])
        sibling_labels[file_parent].append((rel_parts[-1], f"{f.stem.replace('-', ' ')} {fm.description or ''}"))

        body_start = (fm.end_line + 1) if fm.present else 1
        if not headings:
            text = "\n".join(lines[body_start - 1:])
            if len(text.strip()) >= 40:
                units.append((file_node, "/".join(file_parent), text))
        else:
            # Determine leaf headings (headings with no child heading inside their range)
            for idx, h in enumerate(headings):
                has_child = (
                    idx + 1 < len(headings)
                    and headings[idx + 1].level > h.level
                    and headings[idx + 1].start_line <= h.end_line
                )
                segs = tuple(s.strip() for s in h.path_key.split(">"))
                h_parent = file_node + segs[:-1]
                children_map[h_parent].add(segs[-1])
                sibling_labels[h_parent].append((segs[-1], h.title))
                if not has_child:
                    text = "\n".join(lines[h.start_line - 1 : h.end_line])
                    if len(text.strip()) >= 40:
                        units.append((file_node + segs, "/".join(file_parent), text))

    # Shape stats
    depths = [len(u[0]) - 1 for u in units] or [0]
    fanouts = [len(ch) for ch in children_map.values() if ch] or [0]
    mean_depth = sum(depths) / len(depths)
    max_depth = max(depths)
    mean_fan = sum(fanouts) / len(fanouts)
    max_fan = max(fanouts)

    # B1: Sibling label distinguishability
    b1_group_means = []
    worst_b1 = (1.0, "", "", "")
    for parent, items in sibling_labels.items():
        # deduplicate by label key
        dedup = list({k: v for k, v in items}.items())
        if len(dedup) < 2:
            continue
        vecs = _tfidf_vectors([tokenize(v) for _, v in dedup])
        pair_dists = []
        for i in range(len(dedup)):
            for j in range(i + 1, len(dedup)):
                d = 1.0 - _cosine(vecs[i], vecs[j])
                pair_dists.append(d)
                if d < worst_b1[0]:
                    worst_b1 = (d, "/".join(parent), dedup[i][0], dedup[j][0])
        if pair_dists:
            b1_group_means.append(sum(pair_dists) / len(pair_dists))
    b1_mean = (sum(b1_group_means) / len(b1_group_means)) if b1_group_means else None
    b1_min = worst_b1[0] if b1_group_means else None
    if b1_min is not None and b1_min < 0.35:
        warnings.append(
            f"Confusable sibling labels (B1 min={b1_min:.2f}) under {worst_b1[1]}: '{worst_b1[2]}' vs '{worst_b1[3]}'."
        )

    # B2, B3, B4 over leaf content units
    b2_lift = None
    b3_leak = None
    b4_spearman = None
    leaked_units: List[str] = []

    if len(units) >= 3:
        u_vecs = _tfidf_vectors([tokenize(u[2]) for u in units])
        by_group: Dict[str, List[int]] = defaultdict(list)
        for idx, u in enumerate(units):
            by_group[u[1]].append(idx)

        same_sims, cross_sims = [], []
        tree_dists, content_dists = [], []
        for i in range(len(units)):
            for j in range(i + 1, len(units)):
                sim = _cosine(u_vecs[i], u_vecs[j])
                if units[i][1] == units[j][1]:
                    same_sims.append(sim)
                else:
                    cross_sims.append(sim)
                tree_dists.append(float(_tree_distance(units[i][0], units[j][0])))
                content_dists.append(1.0 - sim)

        if same_sims and cross_sims:
            cross_mean = sum(cross_sims) / len(cross_sims)
            if cross_mean > 1e-6:
                b2_lift = (sum(same_sims) / len(same_sims)) / cross_mean

        if len(by_group) >= 2:
            centroids: Dict[str, Dict[str, float]] = {}
            for g, idxs in by_group.items():
                c: Dict[str, float] = defaultdict(float)
                for idx in idxs:
                    for k, v in u_vecs[idx].items():
                        c[k] += v / len(idxs)
                norm = math.sqrt(sum(v * v for v in c.values())) or 1.0
                centroids[g] = {k: v / norm for k, v in c.items()}
            leaks = 0
            for idx, u in enumerate(units):
                own_g = u[1]
                own_sim = _cosine(u_vecs[idx], centroids[own_g])
                best_other_g, best_other_sim = None, -1.0
                for g, cent in centroids.items():
                    if g == own_g:
                        continue
                    s = _cosine(u_vecs[idx], cent)
                    if s > best_other_sim:
                        best_other_g, best_other_sim = g, s
                if best_other_sim > own_sim + 0.05:
                    leaks += 1
                    leaked_units.append(f"{'/'.join(u[0][1:])} -> nearer {best_other_g}")
            b3_leak = leaks / len(units)
            if leaked_units:
                warnings.append(
                    f"Scope leakage (B3={b3_leak:.2f}): {len(leaked_units)} unit(s) sit lexically closer to another group (e.g., {leaked_units[0]})."
                )

        b4_spearman = _spearman(tree_dists, content_dists)

    report = {
        "root": display_path(root, root),
        "shape": {
            "dirs": len(dirs_seen),
            "files": len(files),
            "leaf_units": len(units),
            "total_bytes": total_bytes,
            "mean_depth": round(mean_depth, 2),
            "max_depth": max_depth,
            "mean_fanout": round(mean_fan, 2),
            "max_fanout": max_fan,
            "cross_refs": xref_count,
        },
        "taxonomy_metrics": {
            "B1_label_distinction_mean": round(b1_mean, 3) if b1_mean is not None else None,
            "B1_label_distinction_min": round(b1_min, 3) if b1_min is not None else None,
            "B2_sibling_cohesion_lift": round(b2_lift, 3) if b2_lift is not None else None,
            "B3_scope_leakage": round(b3_leak, 3) if b3_leak is not None else None,
            "B4_distance_relatedness_spearman": round(b4_spearman, 3) if b4_spearman is not None else None,
        },
        "errors": errors,
        "warnings": warnings,
    }

    if args.json:
        print(json.dumps(report, indent=2))
    else:
        s = report["shape"]
        m = report["taxonomy_metrics"]
        print(f"Memory Health Audit — {report['root']}/")
        print(
            f"  Shape: {s['dirs']} dirs, {s['files']} files, {s['leaf_units']} leaf units, "
            f"{human_size(s['total_bytes'])}, depth {s['mean_depth']}/{s['max_depth']}, "
            f"fanout {s['mean_fanout']}/{s['max_fanout']}, x-refs {s['cross_refs']}"
        )
        print(
            "  Taxonomy (arXiv:2607.26637 §D.4): "
            f"B1={m['B1_label_distinction_mean']}/{m['B1_label_distinction_min']}  "
            f"B2={m['B2_sibling_cohesion_lift']}  "
            f"B3={m['B3_scope_leakage']}  "
            f"B4={m['B4_distance_relatedness_spearman']}"
        )
        if errors:
            print(f"\nErrors ({len(errors)}):")
            for e in errors:
                print(f"  [ERROR] {e}")
        if warnings:
            print(f"\nWarnings ({len(warnings)}):")
            for w in warnings:
                print(f"  [WARN]  {w}")
        if not errors and not warnings:
            print("\nStatus: HEALTHY (0 errors, 0 warnings)")
        elif not errors:
            print(f"\nStatus: PASS with {len(warnings)} warning(s)")
        else:
            print(f"\nStatus: FAILED ({len(errors)} error(s), {len(warnings)} warning(s))")

    return 1 if errors else 0


# ---------------------------- CLI Parser ----------------------------

def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="mem.py",
        description="Filesystem-based agent memory harness (arXiv:2607.26637).",
    )
    p.add_argument("--root", type=Path, default=None, help="Path to memory root directory.")
    sub = p.add_subparsers(dest="cmd", required=True)

    s_sur = sub.add_parser("survey", help="List tree with frontmatter descriptions, or view a file range.")
    s_sur.add_argument("subpath", nargs="?", default=None, help="Optional subdirectory or file path.")
    s_sur.add_argument("--depth", type=int, default=3, help="Max directory depth to expand (default: 3).")
    s_sur.add_argument("--type", default=None, help="Filter by metadata.type.")
    s_sur.add_argument("--status", default=None, help="Filter by metadata.status.")
    s_sur.add_argument("--start-line", type=int, default=None, help="Start line when viewing a single file.")
    s_sur.add_argument("--end-line", type=int, default=None, help="End line when viewing a single file (-1 = EOF).")
    s_sur.add_argument("--include-archive", action="store_true", help="Include _archive/ entries.")

    s_toc = sub.add_parser("toc", help="Show heading outline and line ranges of a memory file.")
    s_toc.add_argument("file", help="Path to memory file.")

    s_sec = sub.add_parser("section", help="Read a specific Markdown section by heading path.")
    s_sec.add_argument("file", help="Path to memory file.")
    s_sec.add_argument("section_path", help="Heading path, e.g. '# Architecture > ## Auth'.")

    s_grp = sub.add_parser("grep", help="Regex search across memory files.")
    s_grp.add_argument("pattern", help="Regex pattern.")
    s_grp.add_argument("--path", default=None, help="Subtree or file to scope search.")
    s_grp.add_argument("--type", default=None, help="Filter by metadata.type.")
    s_grp.add_argument("-i", "--ignore-case", action="store_true", help="Case-insensitive search.")
    s_grp.add_argument("--max", type=int, default=50, help="Max matching lines (default: 50).")
    s_grp.add_argument("--include-archive", action="store_true")

    s_bm = sub.add_parser("search", help="Ranked BM25 keyword search over whole memory files.")
    s_bm.add_argument("query", help="Search keywords or question.")
    s_bm.add_argument("--path", default=None, help="Subtree to scope search.")
    s_bm.add_argument("--type", default=None, help="Filter by metadata.type.")
    s_bm.add_argument("--top-k", type=int, default=8, help="Max results (default: 8).")
    s_bm.add_argument("--include-archive", action="store_true")

    s_cr = sub.add_parser("create", help="Create a new memory file with validated frontmatter.")
    s_cr.add_argument("rel_path", help="Relative path ending in .md (kebab-case stem).")
    s_cr.add_argument("--description", required=True, help="One-line retrieval description + use-when condition.")
    s_cr.add_argument("--type", required=True, choices=sorted(VALID_TYPES))
    s_cr.add_argument("--status", default="active", choices=sorted(VALID_STATUSES))
    s_cr.add_argument("--scope", default=None, help="Optional applicability scope.")
    s_cr.add_argument("--body", default=None, help="Inline markdown body text.")
    s_cr.add_argument("--body-file", default=None, help="Path to file containing markdown body.")

    s_rn = sub.add_parser("rename", help="Move/rename a file or directory and update frontmatter + x-refs.")
    s_rn.add_argument("old_path", help="Existing path inside memory root.")
    s_rn.add_argument("new_path", help="New path inside memory root.")
    s_rn.add_argument("--dry-run", action="store_true")

    s_chk = sub.add_parser("check", help="Audit store health, links, outcome gating, and taxonomy metrics.")
    s_chk.add_argument("--stale-days", type=int, default=90, help="Flag active entries older than N days.")
    s_chk.add_argument("--max-kb", type=int, default=24, help="Warn if a single memory file exceeds N KB.")
    s_chk.add_argument("--json", action="store_true", help="Output JSON report.")

    return p


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    root = (args.root or default_memory_root()).resolve()
    if not root.exists():
        print(f"Memory root does not exist: {root}", file=sys.stderr)
        return 1

    dispatch = {
        "survey": cmd_survey,
        "toc": cmd_toc,
        "section": cmd_section,
        "grep": cmd_grep,
        "search": cmd_search,
        "create": cmd_create,
        "rename": cmd_rename,
        "check": cmd_check,
    }
    return dispatch[args.cmd](args, root)


if __name__ == "__main__":
    raise SystemExit(main())
