"""Auditoria estática de símbolos walden_* e chamadas ao núcleo do Walden.

Lê core/*.blood, src/**/*.rs e, opcionalmente, relatórios textuais de dumpbin.
A busca parte das chamadas diretas do Rust fora dos testes e segue funções
Blood e métodos Tipo.nome no namespace comum. Receptores sem tipo comprovado
geram alertas e caminhos incertos. Não prova execução a partir de main, não resolve
macros, cfg arbitrário ou todos os ponteiros e não valida tipos da ABI.
Não executa os artefatos, não calcula linhas e não altera a medição de produção.
Saída 0 sem alertas, 1 com alertas, 2 se a análise não pôde ser concluída.
"""
import argparse
import codecs
import json
import re
import stat
import sys
from collections import ChainMap, defaultdict, deque
from dataclasses import dataclass
from pathlib import Path, PurePosixPath


def checked(path):
    info = path.lstat()
    if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f"Link ou junção fora do escopo: {path}")
    return path


def read_sources(root):
    """Somente as duas árvores de fontes. Nunca procurar artefatos de build."""
    def visit(directory, suffix):
        for path in sorted(checked(directory).iterdir()):
            if path.name.startswith(".") or path.name in ("target", "vendor", "node_modules"):
                continue
            if checked(path).is_dir():
                if suffix == ".rs":
                    yield from visit(path, suffix)
            elif path.suffix == suffix and path.name != "package.blood":
                yield path.relative_to(root).as_posix(), path.read_text(encoding="utf-8-sig")

    files = dict(visit(checked(root) / "core", ".blood"))
    files.update(visit(root / "src", ".rs"))
    return files


def test_file(path):
    p = PurePosixPath(path)
    return (path == "src/smoke.rs" or "tests" in p.parts or p.stem == "tests"
            or p.stem.endswith(("_test", "_tests")))


# Preservar posições e quebras de linha. Uma aspa marca o começo do literal
# para distinguir test "..." e @export("...") de exemplos nos comentários.
TOKEN = re.compile(r"""//[^\n]*|/\*|\b[bc]?r(?P<raw>#{0,255})"|"(?:[^"\\]|\\.)*"|"""
                   r"""'(?:[^'\\\n]|\\(?:u\{[^}]*\}|x\w\w|.))'|""" + '"', re.S)
COMMENT = re.compile(r"/\*|\*/")
DELIMITER = re.compile(r"[][(){};]")


def mask(text, *, rust=False):
    marked = list(text)
    end = 0
    while True:
        token = TOKEN.search(text, end)
        if not token:
            break
        start = token.start()
        end = token.end()
        if token.group() == "/*":
            depth = 1
            for part in COMMENT.finditer(text, end):
                depth += 1 if part.group() == "/*" else -1
                if not depth:
                    end = part.end()
                    break
            else:
                raise ValueError("Comentário sem fechamento")
        elif token["raw"] is not None:
            close = '"' + token["raw"]
            pos = text.find(close, end)
            if pos < 0:
                raise ValueError("Literal Rust sem fechamento")
            end = pos + len(close)
        elif token.group() == '"':
            raise ValueError("String sem fechamento")
        marked[start:end] = re.sub(r"[^\n]", " ", text[start:end])
        if text[start] == '"':
            marked[start] = '"'
        elif rust and (token["raw"] is not None or text[start] == "'"):
            marked[start] = "~"  # literal não vazio, distinto de comentário
    return "".join(marked)


def item(shape, start):
    """Limites do primeiro corpo ou item terminado em ; depois de start."""
    stack = []
    for token in DELIMITER.finditer(shape, start):
        c = token.group()
        if c == ";" and not stack:
            return token.start(), token.end()
        if c in "([{":
            if not stack and c == "{":
                opening = token.start()
            stack.append(c)
        elif c in ")]}":
            if not stack or stack.pop() != {")": "(", "]": "[", "}": "{"}[c]:
                break
            if c == "}" and not stack:
                return opening, token.end()
    raise ValueError("Item incompleto ou delimitadores incompatíveis")


def location(path, text, offset):
    return f"{path}:{text.count(chr(10), 0, offset) + 1}"


@dataclass
class Function:
    site: str
    calls: dict
    testing: bool


DECL = re.compile(r'(?P<export>@export\s*\(\s*(?P<literal>")\s*\)\s*'
                  r'(?:@\w+(?:\([^()]*\))?\s*)*(?:(?:pub|priv)\s+)?)?'
                  r'\bfn\s+(?P<name>\w+(?:\s*\.\s*\w+)?)\s*(?=[(<])|(?P<test>\btest\s+")|@export\b')
TYPE = r"(?:\[\s*\w+\s*\]|\w+|\[)"
PARAM = re.compile(r"\b(\w+)\s*:\s*(" + TYPE + ")")
RETURN_TYPE = re.compile(r"\)\s*->\s*(" + TYPE + ")")
INITIALIZER = re.compile(r"\s*=\s*(?:(?:move|mut)\s+)?(\w+)(?:\s*\.\s*(\w+))?\s*([({.\[?])?")
ITERABLE = re.compile(r"\s*(?:mut\s+)?(\w+)\s*(?=\{)")
BODY = re.compile(r"(?P<brace>[{}])|\bfor\s+(?P<loop>\w+)\s+in\b"
                  r"|\blet\s+(?:mut\s+)?(?P<var>\w+)(?:\s*:\s*(?P<type>" + TYPE + r"))?"
                  r"|(?P<receiver>(?:\b\w+\s*\.\s*)*)\b(?P<call>\w+)\s*(?=\()")


@dataclass
class BloodBody:
    path: str
    name: str  # vazio para um bloco test
    shape: str
    signature: str
    start: int
    end: int


def local_type(body, token, scope, returns):
    if token["type"]:
        return token["type"]
    init = INITIALIZER.match(body.shape, token.end(), body.end)
    if not init:
        return None
    value, method, suffix = init.groups()
    if not suffix and not method:
        return scope.get(value)
    if suffix not in ("{", "("):
        return None
    # Uma cadeia pode mudar o tipo. Não propagar o retorno da primeira
    # chamada para o resultado de fabrica().outra(), nem para um campo.
    close = ")" if suffix == "(" else "}"
    depth = 1
    for part in DELIMITER.finditer(body.shape, init.end(), body.end):
        if part.group() == suffix:
            depth += 1
        elif part.group() == close:
            depth -= 1
            if depth == 0:
                rest = body.shape[part.end():body.end].lstrip()
                if rest.startswith((".", "[", "?")):
                    return None
                if suffix == "{":
                    return value if not method else None
                if method:
                    value = f"{scope.get(value, value)}.{method}"
                return returns.get(value)
    return None


def blood_calls(body, functions, methods, types, returns, tests, unresolved):
    """Só uma evidência de tipo liga p.f() a Tipo.f. Nunca ligar a f livre."""
    calls = functions[body.name].calls if body.name else tests
    scope = ChainMap(dict(PARAM.findall(body.signature)))
    next_block = {}
    for token in BODY.finditer(body.shape, body.start, body.end):
        if token["loop"]:
            iterator = ITERABLE.match(body.shape, token.end(), body.end)
            seq = scope.get(iterator[1]) if iterator else None
            element = re.fullmatch(r"\[\s*(\w+)\s*\]", seq or "")
            next_block[token["loop"]] = element[1] if element else None
            continue
        if token["brace"]:
            if token["brace"] == "{":
                scope = scope.new_child(next_block)
                next_block = {}
            else:
                scope = scope.parents
            continue
        if token["var"]:
            # Uma declaração sem tipo conhecido também oculta a de fora.
            scope[token["var"]] = local_type(body, token, scope, returns)
            continue
        name = token["call"]
        receiver = re.sub(r"\s+", "", token["receiver"]).rstrip(".")
        prefix = body.shape[body.start:token.start()].rstrip()
        if prefix.endswith("@"):
            continue
        site = location(body.path, body.shape, token.start())
        if receiver or prefix.endswith("."):
            if name not in methods or receiver.split(".", 1)[0] == "std":
                continue
            # obj.campo.f() não é uma chamada na variável local campo.
            if prefix.endswith("."):
                receiver = "?"
            owner = scope.get(receiver, receiver if receiver in types else None)
            if not owner:
                choices = methods[name]
                if body.name and not functions[body.name].testing:
                    choices = [key for key in choices if not functions[key].testing]
                if choices:
                    unresolved.append((body.name, site, f"{receiver}.{name}", choices))
                continue
            name = f"{owner}.{name}"
        if name in functions:
            calls.setdefault(name, site)


def blood_sources(sources):
    functions, symbols, tests, unresolved = {}, {}, {}, []
    bodies, types, returns = [], set(), {}
    for path, text in sorted(sources.items()):
        if not PurePosixPath(path).match("core/*.blood") or path == "core/package.blood":
            continue
        shape = mask(text)
        types.update(re.findall(r"\b(?:struct|enum)\s+(\w+)", shape))
        cursor = 0
        for marker in DECL.finditer(shape):
            if marker.start() < cursor:
                continue
            name = re.sub(r"\s+", "", marker["name"] or "")
            site = location(path, text, marker.start())
            if not name and not marker["test"]:
                raise ValueError(f"{site} @export sem declaração reconhecível")
            first, cursor = item(shape, marker.end())
            if shape[first] != "{":
                raise ValueError(f"{site} função Blood sem corpo")
            signature = shape[marker.end():first]
            bodies.append(BloodBody(path, name, shape, signature, first + 1, cursor - 1))
            if marker["test"]:
                continue
            if name in functions:
                raise ValueError(f"{site} função ambígua {name}, também em {functions[name].site}")
            functions[name] = Function(location(path, text, marker.start("name")), {}, test_file(path))
            result = RETURN_TYPE.search(signature)
            if result:
                returns[name] = result[1]
            if marker["export"]:
                literal = re.match(r'"([^"\\]+)"', text[marker.start("literal"):])
                if not literal:
                    raise ValueError(f"{site} nome de exportação inválido")
                symbol = literal[1]
                if symbol.startswith("walden_") and not test_file(path):
                    if symbol in symbols:
                        raise ValueError(f"{site} símbolo duplicado {symbol}, também em {symbols[symbol][1]}")
                    symbols[symbol] = (name, site)
    if not any(not fn.testing for fn in functions.values()):
        raise ValueError("Nenhuma função de produção em core/*.blood")
    # A ordem dos arquivos não determina os tipos disponíveis em cada corpo.
    methods = defaultdict(list)
    for name in sorted(functions):
        if "." in name:
            owner, method = name.split(".")
            types.add(owner)
            methods[method].append(name)
    for body in bodies:
        blood_calls(body, functions, methods, types, returns, tests, unresolved)
    return functions, symbols, tests, unresolved


ATTRIBUTES = re.compile(r"(?:#\s*\[[^][]*\]\s*)+")
INNER = re.compile(r"\s*(?:#\s*!\s*\[[^][]*\]\s*)+")
TEST = re.compile(r"#\[test\]|#\[cfg\((?:test,?\)|all\((?:[^(),\]]+,)*test[,)]|any\(test,?\))")
USE = re.compile(r"\buse\s+([^;]+);")
ALIAS = re.compile(r"\b(walden_\w+)(?:\s+as\s+(\w+))?")
LOCAL_FN = re.compile(r"\bfn\s+(\w+)\s*(?:<[^{};]*>)?\s*\([^;{}]*\)[^;{}]*\{")
IDENT = re.compile(r"\b\w+\b")


def test_attribute(match):
    return TEST.search(re.sub(r"\s", "", match.group()).replace("#!", "#"))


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


def rust_regions(shapes):
    """Separar os itens de teste antes de procurar chamadas, inclusive mod x;."""
    regions = defaultdict(list)
    excluded = {path for path in shapes if test_file(path)}
    for path, shape in shapes.items():
        attrs = INNER.match(shape)
        if attrs and test_attribute(attrs):
            excluded.add(path)
        end = 0
        for marker in ATTRIBUTES.finditer(shape):
            if marker.start() < end or not test_attribute(marker):
                continue
            end = rust_field_end(shape, marker)
            if end is None:
                _, end = item(shape, marker.end())
            regions[path].append((marker.start(), end))
            module = re.search(r"\bmod\s+(\w+)\s*;", shape[marker.end():end])
            if module and shape[end - 1] == ";":
                p = PurePosixPath(path)
                base = p.parent if p.stem in ("main", "lib", "mod") else p.with_suffix("")
                prefix = (base / module[1]).as_posix()
                excluded.update(f for f in shapes if f == prefix + ".rs" or f.startswith(prefix + "/"))
    for path in excluded:
        regions[path] = [(0, len(shapes[path]))]
    return regions


def rust_sources(sources, symbols):
    shapes = {p: mask(s, rust=True) for p, s in sorted(sources.items())
              if p.startswith("src/") and p.endswith(".rs")}
    if not shapes:
        raise ValueError("Nenhum fonte em src/**/*.rs")
    regions = rust_regions(shapes)
    direct, tests, references = defaultdict(list), defaultdict(list), defaultdict(list)
    for path, shape in shapes.items():
        def is_test(offset):
            return any(start <= offset < end for start, end in regions[path])

        aliases, test_aliases = {}, {}
        for use in USE.finditer(shape):
            names = test_aliases if is_test(use.start()) else aliases
            for name in ALIAS.finditer(use[1]):
                if name[2] and name[2] != "_":
                    names[name[2]] = name[1]
        # A declaração de use não é uma chamada nem um ponteiro de função.
        shape = USE.sub(lambda m: " " * len(m.group()), shape)
        local = {m[1] for m in LOCAL_FN.finditer(shape) if not is_test(m.start())}
        for ident in IDENT.finditer(shape):
            raw = ident.group()
            if not raw.startswith("walden_") and raw not in aliases and raw not in test_aliases:
                continue
            before = shape[:ident.start()].rstrip()
            if before.endswith(".") or re.search(r"\bfn$", before):
                continue
            testing = is_test(ident.start())
            if before.endswith("::"):
                name = raw
            elif testing and raw in test_aliases:
                name = test_aliases[raw]
            elif raw in local:
                continue
            else:
                name = aliases.get(raw, raw)
            if not name.startswith("walden_"):
                continue
            # O bindgen do Walden também gera tipos walden_PascalCase.
            if name not in symbols and re.match(r"walden_[A-Z]", name):
                continue
            site = location(path, sources[path], ident.start())
            if re.match(r"\s*\(", shape[ident.end():]):
                (tests if testing else direct)[name].append(site)
            elif not testing and name in symbols:
                references[name].append(site)
    return direct, tests, references


def paths(functions, roots, testing=False, candidates=None):
    """Busca em largura. Uma testemunha mínima por função, inclusive em ciclos."""
    found = {}
    queue = deque(([name], site) for name, site in sorted(roots.items()) if name in functions)
    while queue:
        chain, site = queue.popleft()
        name = chain[-1]
        fn = functions[name]
        if name in found or (fn.testing and not testing):
            continue
        found[name] = (chain, site)
        calls = fn.calls
        if candidates and name in candidates:
            calls = {**candidates[name], **calls}
        for child, call in calls.items():
            if child in functions and child not in found:
                queue.append((chain + [child], call))
    return found


def decode_dump(data):
    if data.startswith((codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE)):
        text = data.decode("utf-16")
    else:
        try:
            text = data.decode("utf-8-sig")
        except UnicodeDecodeError:
            text = data.decode("cp1252")
    if "\0" in text:
        raise ValueError("Esperado texto do dumpbin, recebido conteúdo binário")
    return text


# O primeiro nome é o símbolo. Não aceitar o alvo de um encaminhamento,
# nomes em comentários, nomes de outra DLL ou decoração como equivalências.
DLL = re.compile(r"\s*([^\s/\\]+\.dll)\s*", re.I)
IMPORT_ROW = re.compile(r"^\s*(?:[0-9a-fA-F]+\s+){1,2}(\S+)(?:\s+\(.*\))?\s*$")
EXPORT_HEADER = re.compile(r"^\s*ordinal\s+\S+\s+RVA\s+\S+", re.I)
EXPORT_ROW = re.compile(r"^\s*\d+\s+[0-9a-fA-F]+\s+(?:[0-9a-fA-F]+\s+)?(\S+)")
SYMBOL = re.compile(r"(?:__imp_)?_?walden_\w+(?:@\d+)?$")


def dump_symbols(text, *, imports):
    if text is None:
        return None
    target = "walden_core.dll"
    section = None
    sections, populated, names = set(), set(), set()
    flag = "/imports" if imports else "/exports"
    for line in text.splitlines():
        library = DLL.fullmatch(line) if imports else None
        if library or (not imports and EXPORT_HEADER.match(line)):
            section = library[1].lower() if library else target
            sections.add(section)
            continue
        if section is None:
            continue
        if line.strip().lower() == "summary":
            break
        row = (IMPORT_ROW if imports else EXPORT_ROW).match(line)
        if row:
            populated.add(section)
        if section != target:
            continue
        if row and SYMBOL.fullmatch(row[1]):
            names.add(row[1])
        elif not row and "walden_" in line:
            raise ValueError(f"Linha de símbolo não reconhecida em dumpbin {flag}")
    if not populated or target in sections - populated:
        raise ValueError(f"Tabela de dumpbin {flag} ausente ou incompleta")
    return names


def verificar(sources, imports=None, exports=None):
    """Entradas em memória. Cada nome de arquivo é relativo à raiz, com /."""
    functions, symbols, tests, unresolved = blood_sources(sources)
    direct, test_calls, references = rust_sources(sources, symbols)
    imported = dump_symbols(imports, imports=True)
    exported = dump_symbols(exports, imports=False)
    alerts = []

    def warn(code, name, detail):
        alerts.append({"codigo": code, "nome": name, "detalhe": detail})

    def roots(calls):
        return {symbols[s][0]: calls[s][0] for s in calls if s in symbols}

    # As arestas sem receptor comprovado pertencem apenas à busca de
    # possibilidades. Não tornam o método ou seus auxiliares produção.
    candidates = defaultdict(dict)
    for caller, site, expression, choices in unresolved:
        code = "METODO_AMBIGUO" if len(choices) > 1 else "RECEPTOR_INDETERMINADO"
        warn(code, expression, f"{site} tipo não confirmado. Candidatos: {', '.join(choices)}")
        for target in choices:
            candidates[caller].setdefault(target, site)

    # A presença de um nome no executável não prova execução. No máximo
    # evita declarar morta uma função que pode ter uma chamada indireta.
    confirmed = roots(direct)
    production = paths(functions, confirmed)
    possible = roots(references)
    for symbol in sorted((imported or set()) & symbols.keys()):
        possible.setdefault(symbols[symbol][0], "dumpbin /imports")
    tests.update(roots(test_calls))
    testing = paths(functions, tests, testing=True)
    uncertain_tests = {}
    if candidates:
        possible.update(confirmed)
        uncertain_tests = paths(functions, {**candidates.get("", {}), **tests},
                                testing=True, candidates=candidates)
    uncertain = paths(functions, possible, candidates=candidates)
    called = {child for name, fn in functions.items() if not fn.testing
              for child in (fn.calls.keys() | candidates.get(name, {}).keys()) if child != name}

    usage = {}
    for name, fn in sorted(functions.items()):
        if fn.testing:
            continue
        if name in production:
            state, (chain, site) = "producao", production[name]
        elif name in uncertain:
            state, (chain, site) = "incerto", uncertain[name]
        elif name in testing:
            state, (chain, site) = "teste", testing[name]
            warn("FUNCAO_SO_TESTE", name, f"{fn.site} só alcançada por testes, via {site}")
        elif name in uncertain_tests:
            state, (chain, site) = "incerto", uncertain_tests[name]
        else:
            chain, site = [], None
            if name in called:
                state = "sem_caminho"
                warn("SEM_CAMINHO", name, f"{fn.site} sem caminho desde uma entrada de produção")
            else:
                state = "sem_chamada"
                warn("SEM_CHAMADA", name, f"{fn.site} sem chamada localizada")
        usage[name] = {"local": fn.site, "uso": state, "caminho": chain, "evidencia": site}

    abi = {}
    for symbol, (name, site) in sorted(symbols.items()):
        abi[symbol] = {
            "funcao": name, "export": site, "rust": direct.get(symbol, []),
            "rust_testes": test_calls.get(symbol, []), "referencias": references.get(symbol, []),
            "importado": symbol in imported if imported is not None else None,
            "dll": symbol in exported if exported is not None else None,
        }
        if symbol not in direct:
            detail = f"{site} sem chamada direta no Rust de produção"
            if name in production:
                chain, call = production[name]
                detail += f". Uso interno em {call} via {' -> '.join(chain)}"
            if symbol in references:
                warn("REFERENCIA_INDIRETA", symbol, f"{detail}. Referência em {references[symbol][0]}")
            elif symbol in test_calls:
                warn("ABI_SO_TESTE", symbol, f"{detail}. Rust de teste em {test_calls[symbol][0]}")
            else:
                warn("ABI_SEM_CHAMADA", symbol, detail)
    for symbol in sorted(direct.keys() - symbols.keys()):
        warn("RUST_SEM_EXPORT", symbol, f"{direct[symbol][0]} sem @export Blood correspondente")
    if imported is not None:
        for symbol in sorted(direct.keys() - imported):
            warn("RUST_SEM_IMPORT", symbol, f"{direct[symbol][0]} ausente dos imports de walden_core.dll")
        for symbol in sorted(imported - symbols.keys()):
            warn("IMPORT_SEM_EXPORT", symbol, "Importado pelo EXE, sem @export Blood correspondente")
        for symbol in sorted(imported - direct.keys() - references.keys()):
            warn("IMPORT_SEM_RUST", symbol, "Importado pelo EXE, sem referência no Rust de produção")
    if exported is not None:
        for symbol in sorted(symbols.keys() - exported):
            warn("DLL_AUSENTE", symbol, f"{symbols[symbol][1]} ausente da tabela de exports da DLL")
        for symbol in sorted(exported - symbols.keys()):
            warn("DLL_EXTRA", symbol, "Exportado pela DLL, sem @export Blood correspondente")
        for symbol in sorted((imported or set()) - exported):
            warn("IMPORT_SEM_DLL", symbol, "Importado pelo EXE, sem o mesmo nome na DLL")

    return {
        "simbolos": abi, "funcoes": usage, "alertas": alerts,
        "imports": sorted(imported) if imported is not None else None,
        "exports": sorted(exported) if exported is not None else None,
    }


def summary(report):
    symbols = report["simbolos"]
    functions = report["funcoes"]
    used = sum(bool(row["rust"]) for row in symbols.values())
    reached = sum(row["uso"] == "producao" for row in functions.values())
    print(f"{len(symbols)} exports Blood, {used} com chamada direta no Rust de produção.")
    print(f"{reached} de {len(functions)} funções Blood fora dos arquivos de teste têm caminho de produção.")
    for key in ("imports", "exports"):
        names = report[key]
        print(f"dumpbin /{key} " + ("não fornecido" if names is None else f"com {len(names)} nomes walden_*"))
    for alert in report["alertas"]:
        print(f'[{alert["codigo"]}] {alert["nome"]} - {alert["detalhe"]}')
    print("Análise estática de nomes e chamadas. Não valida assinaturas, layouts ou execução.")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", "--raiz", type=Path, default=Path(__file__).resolve().parents[1],
                        help="Raiz da cópia do Walden. Por padrão, a pasta acima de scripts.")
    parser.add_argument("--imports", type=Path, help="Texto local de dumpbin /imports do EXE")
    parser.add_argument("--exports", type=Path, help="Texto local de dumpbin /exports da DLL")
    parser.add_argument("--json", action="store_true", help="Detalhar cada função, símbolo e alerta")
    args = parser.parse_args(argv)

    def read_dump(path):
        return None if path is None else decode_dump(checked(path).read_bytes())

    try:
        report = verificar(read_sources(args.root), read_dump(args.imports), read_dump(args.exports))
    except (OSError, ValueError) as error:
        print(f"Análise incompleta. {error}", file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        summary(report)
    return int(bool(report["alertas"]))


if __name__ == "__main__":
    sys.exit(main())
