"""Contagem local de linhas físicas de produção do Walden, sem executar as fontes.

python -B scripts/contar_producao.py [--root PASTA] [--json | --resumo]

A meta se aplica ao escopo produto (navegador + atualizador + motor).
A maioria é estrita e considera todas as linguagens, sem arredondar. A meta de
60% também usa inteiros: o escopo produto satisfaz 5 * blood >= 3 * total.
Sessenta por cento exato passa. O percentual arredondado não decide a meta.
Cada linha com código vale uma vez, inclusive atributos e delimitadores. Linhas
mistas com JS/HTML/CSS identificado são atribuídas a web. Os números de linha
começam em 1. O hash usa UTF-8 sem BOM e fim de linha LF.

A varredura inclui os módulos escritos à mão, mesmo os de FFI, e não comprova
que foram ligados ao executável. Exclui testes, smoke, publicador, manifestos,
build, scripts auxiliares, benchmarks, protótipos, gerados e dependências.
O motor é uma estimativa estática das linhas novas/substituídas nos pares de
patch, incluindo arquivos Rust incorporados uma vez. Não lê o Servo preparado.
"""
import argparse
import ast
from difflib import SequenceMatcher
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import sys
import tokenize


WEB = {".js", ".mjs", ".ts", ".tsx", ".jsx", ".html", ".css"}
LANGUAGES = ("blood", "rust", "web", "outras")


def summary(files):
    counts = {key: sum(row[key] for row in files) for key in LANGUAGES}
    total = sum(counts.values())
    counts["blood_rust"] = counts["blood"] + counts["rust"]
    return {
        **counts,
        "total": total,
        "percentuais": {k: round(100 * n / total, 4) if total else None for k, n in counts.items()},
        "maioria_blood": 2 * counts["blood"] > total,
        "saldo_blood": 2 * counts["blood"] - total,
        "cinco_blood": 5 * counts["blood"],
        "tres_total": 3 * total,
        "meta_60": 5 * counts["blood"] >= 3 * total,
    }


# Keep newlines and offsets. Rust lifetimes ('a, 'static) are not character literals.
TOKEN = re.compile(r"""//[^\n]*|/\*|\b[bc]?r(?P<raw>#{0,255})"|"(?:[^"\\]|\\.)*"|"""
                   r"""'(?:[^'\\\n]|\\(?:u\{[^}]*\}|x\w\w|.))'|""" + '"', re.S)
BLOCK = re.compile(r"/\*|\*/")
ATTRIBUTES = re.compile(r"(?:#\s*\[[^][]*\]\s*)+")
FILE_ATTRIBUTES = re.compile(r"\s*(?:#!\s*\[[^][]*\]\s*)+")
# The test flag alone or as a direct requirement of all(...). Do not
# discard cfg(any(test, windows)), cfg_attr(test, ...) or cfg(not(test)).
TEST_ATTRIBUTE = re.compile(r"#\[test\]|#\[cfg\((?:test,?\)|all\((?:[^(),\]]+,)*test[,)])")
BLOOD_TEST = re.compile(r'\btest\s+(?=")')
PUNCTUATION = re.compile(r"[][(){};]")


# Embedded web languages are reported together. A mixed physical line is
# attributed to web once, even with multiple fragments or interpolation.
WEB_CODE = re.compile(
    r"<!doctype\s+html\b|</?(?:html|head|title|body|meta|main|script|style|video|h[1-6]|p|div|span)\b"
    r"|\(\s*\)\s*=>|\b(?:document|window)\.\w+\s*[.(=]|\b\w+\.(?:muted|paused)\b"
    r"|\blist(?:\.find\s*\(|\[\{\w+\}\])|\b(?:querySelectorAll?|addEventListener)\s*\(",
    re.I,
)

WEB_TOKENS = re.compile(
    r""""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?:\x60(?:\\.|[^\x60\\])*\x60)"""
    r"|(?P<comment>//[^\n]*|/\*.*?\*/|<!--.*?-->)", re.S,
)


def web_source(text):
    return WEB_TOKENS.sub(lambda m: blank(m.group()) if m["comment"] else m.group(), text)


def python_source(text):
    # Preserve comments inside string literals. A line with any code remains.
    lines = text.split("\n")
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        if token.type == tokenize.COMMENT and not token.line[:token.start[1]].strip():
            lines[token.start[0] - 1] = ""
    return "\n".join(lines)


def blank(text):
    return re.sub(r"[^\n]", " ", text)


def lex(text):
    """Hide comments and string contents before looking for test declarations."""
    parts = []
    snippets = []
    cursor = 0
    while match := TOKEN.search(text, cursor):
        parts.append(text[cursor:match.start()])
        token = match.group()
        cursor = match.end()
        if token == "/*":
            depth = 1
            for boundary in BLOCK.finditer(text, cursor):
                depth += 1 if boundary.group() == "/*" else -1
                if depth == 0:
                    cursor = boundary.end()
                    break
            else:
                raise ValueError("Unclosed block comment")
            parts.append(blank(text[match.start():cursor]))
        elif token.startswith("//"):
            parts.append(blank(token))
        else:
            if token == '"':
                raise ValueError("Unclosed string")
            if match["raw"] is not None:
                end = '"' + match["raw"]
                index = text.find(end, cursor)
                if index < 0:
                    raise ValueError("Unclosed raw string")
                cursor = index + len(end)
                token = text[match.start():cursor]
            if WEB_CODE.search(token):
                # Strip web comments only inside recognized string bodies.
                start = match.end() - match.start() if match["raw"] is not None else 1
                stop = -len(match["raw"] or "") - 1
                token = token[:start] + web_source(token[start:stop]) + token[stop:]
                snippets.append((match.start(), cursor))
            parts.append('"' + re.sub(r"\S", "~", token[1:]))
    parts.append(text[cursor:])
    return "".join(parts), snippets


def item_end(shape, start):
    # Handles both external 'mod tests;' and nested inline modules/functions.
    stack = []
    for mark in PUNCTUATION.finditer(shape, start):
        char = mark.group()
        if char in "([{":
            stack.append(char)
        elif char == ";":
            if not stack:
                return mark.end()
        elif not stack or stack.pop() != {")": "(", "]": "[", "}": "{"}[char]:
            break
        elif char == "}" and not stack:
            return mark.end()
    raise ValueError("Cannot find the end of a test declaration")


# Um campo nomeado começa com "nome:", nunca com um caminho "nome::".
# Só a lista de campos usa vírgula. Funções, mod, blocos e Blood mantêm
# o delimitador de item, inclusive com vírgulas em genéricos e em where.
RUST_FIELD = re.compile(r"(?:pub\b\s*(?:\([^()]*\)\s*)?)?(?:r#)?\w+\s*:(?!:)")
FIELD_MARK = re.compile(r"::|->|=>|#(?=\s*\[)|[][(){}<>,;:]")
PAIRS = {"(": ")", "[": "]", "{": "}", "<": ">"}


def rust_field_end(shape, marker):
    field = RUST_FIELD.match(shape, marker.end())
    pos = marker.start() - 1
    while pos >= 0 and shape[pos].isspace():
        pos -= 1
    if not field and (pos < 0 or shape[pos] not in "(,"):
        return None

    # O último campo pode dispensar a vírgula. O delimitador externo fica
    # na produção. Fragmentos de patch sem abertura exigem vírgula explícita.
    close = None
    depth = 0
    for index in range(pos, -1, -1):
        c = shape[index]
        if c in ")]}":
            depth += 1
        elif c in "([{":
            if not depth:
                close = PAIRS[c]
                break
            depth -= 1
    if not field and close != ")":
        return None

    start = field.end() if field else marker.end()
    stack = []
    end = None
    for token in FIELD_MARK.finditer(shape, start):
        c = token.group()
        if not stack and c in (",", close):
            if not shape[start:token.start()].strip():
                break
            if c == close:
                return token.start()
            if not close:
                return token.end()
            # Verifique o fechamento da lista sem incluir os vizinhos no campo.
            end = token.end()
            stack.append(close)
            continue
        if c in (";", ":", "#") and all(x == ">" for x in stack):
            break  # inclusive '<' ambíguo que englobaria o próximo campo
        if c in ("<", ">") and (end or "}" in stack):
            continue  # comparações fora do campo ou em blocos de expressão
        if c in PAIRS:
            stack.append(PAIRS[c])
        elif c in (")", "]", "}", ">"):
            if not stack or stack.pop() != c:
                break
            if end and not stack:
                return end
    line = shape.count("\n", 0, marker.start()) + 1
    raise ValueError(f"Campo Rust incompleto ou delimitadores incompatíveis na linha {line}")


def production(shape, suffix):
    if suffix not in {".blood", ".rs"}:
        return shape
    if suffix == ".rs" and (inner := FILE_ATTRIBUTES.match(shape)):
        attrs = re.sub(r"\s", "", inner.group()).replace("#!", "#")
        if TEST_ATTRIBUTE.search(attrs):
            return blank(shape)
    markers = BLOOD_TEST if suffix == ".blood" else ATTRIBUTES
    parts = []
    cursor = 0
    for marker in markers.finditer(shape):
        if marker.start() < cursor:
            continue
        if suffix == ".rs":
            attr = re.sub(r"\s", "", marker.group())
            if not TEST_ATTRIBUTE.search(attr):
                continue
        parts.append(shape[cursor:marker.start()])
        end = rust_field_end(shape, marker) if suffix == ".rs" else None
        cursor = end if end is not None else item_end(shape, marker.end())
        parts.append(blank(shape[marker.start():cursor]))
    parts.append(shape[cursor:])
    return "".join(parts)


def occupied(text):
    return {i for i, line in enumerate(text.split("\n"), 1) if line.strip()}


def source(text, suffix):
    language = {".blood": "blood", ".rs": "rust"}.get(suffix, "web" if suffix in WEB else "outras")
    if suffix in WEB:
        shape, snippets = web_source(text), []
    elif suffix == ".py":
        shape, snippets = python_source(text), []
    else:
        shape, snippets = lex(text)
    product = production(shape, suffix)
    kept = occupied(product)
    web = set()
    if language in {"blood", "rust"}:
        for start, end in snippets:
            if product[start] != " ":  # A string inside a test has been blanked.
                first = 1 + text.count("\n", 0, start)
                web.update(range(first, first + text.count("\n", start, end) + 1))
        web &= kept
    counts = dict.fromkeys(LANGUAGES, 0)
    counts[language] = len(kept) - len(web)
    counts["web"] += len(web)
    tests = sorted(occupied(shape) - kept)
    return {**counts, "total": len(kept), "testes": len(tests), "linhas_teste": tests,
            "linhas_web": sorted(web), "sha256_lf": sha256(text.encode()).hexdigest()}


# Search by source type, not a list of existing modules. Bridges may have
# their own crate. Do not enumerate caches, test harnesses or artifacts.
SKIP_DIRS = {"target", "dist", "__pycache__", "node_modules", "vendor", "third_party",
             "bench", "docs", "scripts", "resultados", "resultados-locais", "walden-qa"}
EXCLUDED = {
    "src/smoke.rs": "smoke",
    "updater/src/publisher.rs": "publicador offline",
}
CODE = WEB | {".rs", ".blood", ".c", ".cc", ".cpp", ".cxx", ".h", ".hpp", ".m", ".mm",
              ".go", ".cs", ".java", ".kt", ".swift", ".zig", ".wgsl", ".glsl", ".py"}
DATA = {".md", ".toml", ".lock", ".txt", ".json", ".svg", ".webp", ".png", ".webm",
        ".exe", ".dll", ".lib", ".obj", ".pdb", ".o", ".exp", ".ico", ".rc"}


def checked(path):
    if path.is_symlink() or path.is_junction():
        raise ValueError(f"Linked source path: {path.name}")
    return path


def sources(root, folder):
    for path in sorted(folder.iterdir()):
        if path.name.startswith(".") or path.name in SKIP_DIRS:
            continue
        relative = path.relative_to(root)
        if checked(path).is_dir():
            if relative.as_posix() != "tests":
                yield from sources(root, path)
            continue
        in_tree = bool({"src", "core", "bridge", "ffi"}.intersection(relative.parts))
        if path.name == "build.rs" and not in_tree:
            continue
        suffix = path.suffix.lower()
        if suffix in CODE and (in_tree or "assets" in relative.parts or suffix in {".rs", ".blood"}):
            yield path
        elif in_tree and suffix not in DATA:
            raise ValueError(f"Unclassified source file: {relative.as_posix()}")


def exclusion(name):
    path = Path(name)
    if path.name == "package.blood":
        return "manifesto"
    if ("tests" in path.parts or path.stem == "tests" or
            path.stem.endswith(("_test", "_tests"))):
        return "testes"
    return EXCLUDED.get(name)


def replacements(text):
    """Read the declarative PATCH dictionaries, never import the engine scripts."""
    constants = {}
    attachments = {}
    applied = set()

    def literal(node, names):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            return node.value
        if isinstance(node, ast.Name) and node.id in names:
            return names[node.id]
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Add):
            return literal(node.left, names) + literal(node.right, names)
        raise ValueError(f"Unsupported patch string at line {node.lineno}")

    def pairs(node, names):
        if isinstance(node, ast.Tuple) and len(node.elts) == 2:
            applied.update(attachments[x.id] for x in ast.walk(node.elts[1])
                           if isinstance(x, ast.Name) and x.id in attachments)
            yield tuple(literal(x, names) for x in node.elts)
        elif isinstance(node, ast.List):
            for pair in node.elts:
                yield from pairs(pair, names)
        elif isinstance(node, ast.BinOp) and isinstance(node.op, ast.Add):
            yield from pairs(node.left, names)
            yield from pairs(node.right, names)
        elif isinstance(node, ast.ListComp) and len(node.generators) == 1:
            loop = node.generators[0]
            if (not isinstance(loop.target, ast.Name) or loop.ifs or loop.is_async
                    or not isinstance(loop.iter, (ast.Tuple, ast.List))):
                raise ValueError(f"Unsupported patch loop at line {node.lineno}")
            for value in loop.iter.elts:
                yield from pairs(node.elt, {**names, loop.target.id: literal(value, names)})
        else:
            raise ValueError(f"Unsupported patch list at line {node.lineno}")

    dictionaries = {}
    for statement in ast.parse(text).body:
        # Only these top-level declarations and mutations are part of the
        # patch format. Unsupported writes cannot be treated as zero lines.
        append = False
        if isinstance(statement, ast.Assign) and len(statement.targets) == 1:
            target, value = statement.targets[0], statement.value
        elif isinstance(statement, ast.Expr) and isinstance(statement.value, ast.Call):
            call = statement.value
            if not isinstance(call.func, ast.Attribute):
                continue
            target = call.func.value
            base = target.value if isinstance(target, ast.Subscript) else target
            if not isinstance(base, ast.Name) or not base.id.endswith("PATCH"):
                continue
            if (not isinstance(target, ast.Subscript) or call.func.attr not in {"append", "extend"}
                    or len(call.args) != 1 or call.keywords):
                raise ValueError(f"Unsupported patch change at line {statement.lineno}")
            append = True
            value = call.args[0]
        else:
            if isinstance(statement, (ast.AugAssign, ast.AnnAssign, ast.Delete, ast.Assign)):
                if any(isinstance(x, ast.Name) and x.id.endswith("PATCH") for x in ast.walk(statement)):
                    raise ValueError(f"Unsupported patch assignment at line {statement.lineno}")
            continue

        if isinstance(target, ast.Name):
            if isinstance(value, ast.Constant) and isinstance(value.value, str):
                constants[target.id] = value.value
            if isinstance(value, ast.Call):
                # Allow only literal sibling Rust files, never arbitrary file I/O.
                local = re.fullmatch(
                    r"Path\(__file__\)\.with_name\('([\w-]+\.rs)'\)\.read_text\((?:encoding='utf-8')?\)",
                    ast.unparse(value),
                )
                if local:
                    attachments[target.id] = local[1]
                    constants[target.id] = ""  # Credit it once under its own name.
            if not target.id.endswith("PATCH"):
                continue
            var = target.id
            if var in dictionaries:
                raise ValueError(f"Redefined patch dictionary: {var}")
            seen = dictionaries[var] = set()
            if isinstance(value, ast.BinOp) and isinstance(value.op, ast.BitOr):
                if not isinstance(value.left, ast.Name) or value.left.id not in dictionaries:
                    raise ValueError("Unknown patch merge")
                seen.update(dictionaries[value.left.id])
                value = value.right
            if not isinstance(value, ast.Dict) or None in value.keys:
                raise ValueError(f"Unsupported patch dictionary at line {statement.lineno}")
            groups = zip(value.keys, value.values)
        elif (isinstance(target, ast.Subscript) and isinstance(target.value, ast.Name)
              and target.value.id.endswith("PATCH")):
            var = target.value.id
            if var not in dictionaries:
                raise ValueError(f"Unknown patch dictionary: {var}")
            seen = dictionaries[var]
            groups = [(target.slice, value)]
        else:
            continue
        for key, group in groups:
            name = literal(key, constants)
            if append != (name in seen):
                raise ValueError(f"Missing or overwritten patch entry: {var}[{name}]")
            seen.add(name)
            if name.endswith(".rs"):
                for pair in pairs(group, constants):
                    yield name, pair
    if not dictionaries:
        raise ValueError("No patch dictionaries found")
    for attachment in sorted(applied):
        yield attachment, None


def added_lines(before, after):
    """Only new or replaced code, excluding shared context and pure deletions."""
    shape, _ = lex(after)
    code = occupied(production(shape, ".rs"))
    delta = SequenceMatcher(None, before.splitlines(), after.splitlines(), autojunk=False)
    return sum(len(code.intersection(range(j + 1, end + 1)))
               for kind, _, _, j, end in delta.get_opcodes() if kind != "equal")


def engine_files(root):
    files = {}
    for name in ("scripts/motor.py", "scripts/quadros.py"):
        targets = {}
        try:
            text = checked(root / name).read_text(encoding="utf-8-sig")
            changes = list(replacements(text))
        except (ValueError, SyntaxError) as error:
            raise ValueError(f"{name} - {error}") from error
        for target, pair in changes:
            if pair is None:
                attachment = f"scripts/{target}"
                files[attachment] = source(checked(root / attachment).read_text(encoding="utf-8-sig"), ".rs")
                continue
            counts = targets.setdefault(target, {"pares": 0, "rust": 0})
            counts["pares"] += 1
            counts["rust"] += added_lines(*pair)
        n = sum(t["rust"] for t in targets.values())
        files[name] = {**dict.fromkeys(LANGUAGES, 0), "rust": n, "total": n,
                       "alvos": targets, "sha256_lf": sha256(text.encode()).hexdigest()}
    return files


def medir(root):
    """Return a JSON-compatible report with project-relative paths."""
    root = Path(root)
    files = {}
    excluded = {}
    for required in ("core", "src", "updater", "updater/src", "scripts"):
        if not checked(root / required).is_dir():
            raise ValueError(f"Missing source folder: {required}")
    for path in sources(root, root):
        name = path.relative_to(root).as_posix()
        if reason := exclusion(name):
            excluded[name] = reason
            continue
        try:
            counts = source(path.read_text(encoding="utf-8-sig"), path.suffix.lower())
        except ValueError as error:
            raise ValueError(f"{name} - {error}") from error
        group = "atualizador" if name.startswith("updater/") else "navegador"
        files[name] = {"escopo": group, **counts}
    for name, counts in engine_files(root).items():
        files[name] = {"escopo": "motor", **counts}
    scopes = {
        "motor": ("motor",),
        "navegador_motor": ("navegador", "motor"),
        "produto": ("navegador", "atualizador", "motor"),
        "navegador": ("navegador",),
        "atualizador": ("atualizador",),
        "navegador_atualizador": ("navegador", "atualizador"),
    }
    return {
        "escopo_meta": "produto",
        "arquivos": files,
        "excluidos": excluded,
        "escopos": {
            key: summary([f for f in files.values() if f["escopo"] in groups])
            for key, groups in scopes.items()
        },
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", "--raiz", type=Path, default=Path(__file__).resolve().parents[1],
                        help="Raiz da cópia do Walden. Por padrão usa a pasta acima de scripts.")
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--json", action="store_true", help="JSON completo por arquivo e escopo (padrão).")
    output.add_argument("--resumo", action="store_true", help="Somente os totais dos escopos em JSON.")
    args = parser.parse_args(argv)
    try:
        report = medir(args.root)
    except (ValueError, OSError, SyntaxError, tokenize.TokenError) as error:
        print(f"Medição incompleta. {error}", file=sys.stderr)
        return 2
    print(json.dumps(report["escopos"] if args.resumo else report, indent=2, sort_keys=True))
    produto = report["escopos"]["produto"]
    print(
        f"produto 5 * blood >= 3 * total: {str(produto['meta_60']).lower()} "
        f"(5 * {produto['blood']} = {produto['cinco_blood']}; "
        f"3 * {produto['total']} = {produto['tres_total']})",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
