"""Only synthetic sources, under this checkout. No compiler or browser."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from .contar_producao import main, medir
else:
    from contar_producao import main, medir


class ProductionTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory(dir=Path(__file__).resolve().parent)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.put("core/policy.blood", "namespace walden\npub fn ready() -> bool { true }\n")
        self.put("src/main.rs", "fn main() {}\n")
        self.put("updater/src/lib.rs", "pub fn launch() {}\n")
        self.put("scripts/motor.py", 'PATCH = {"view.rs": [("original", "replacement")]}\n')
        self.put("scripts/quadros.py", "API_PATCH = {}\n")

    def put(self, name, source):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")

    def test_all_production_languages_and_ffi_affect_strict_majority(self):
        self.put("src/api/bridge.rs", 'unsafe extern "C" { fn walden(); }\n')
        self.put("core/sub/new.blood", "// new\na\nb\nc\n")
        self.put("src/widget.js", "// client\nstart()\n")
        self.put("updater/src/menu.rs", "fn menu() {}\n")
        report = json.loads(json.dumps(medir(self.root)))
        scopes = report["escopos"]
        self.assertEqual(scopes["navegador"]["total"], 8)
        self.assertEqual(scopes["atualizador"]["total"], 2)
        self.assertEqual(scopes["navegador"]["blood"], 5)
        self.assertEqual(scopes["navegador"]["rust"], 2)
        self.assertEqual(scopes["navegador"]["web"], 1)
        self.assertTrue(scopes["navegador"]["maioria_blood"])
        self.assertFalse(scopes["navegador_atualizador"]["maioria_blood"])
        self.assertEqual(report["arquivos"]["src/api/bridge.rs"]["rust"], 1)

    def test_report_separates_tests_smoke_metadata_and_generated_files(self):
        for name in ("core/package.blood", "core/schedule_test.blood", "src/interaction_tests.rs",
                     "src/smoke.rs", "updater/src/tests.rs", "updater/src/publisher.rs"):
            self.put(name, "excluded\n")
        for name in ("core/AGENTS.md", "build.rs", "src/target/generated.rs", "core/.blood/lib.blood",
                     "bench/plot.html", "tests/isolation.rs", "target/blood.rs", "Walden-v2.html",
                     "scripts/not_a_bridge.py", ".tools/motor/servo.rs", "updater/build.rs"):
            self.put(name, "ignored\n")
        self.put("src/blood.rs", "fn ffi() {}\n")  # A handwritten bridge, not OUT_DIR.
        self.put("src/ffi/helper.c", "int f(void);\n")
        report = medir(self.root)
        self.assertEqual(report["escopos"]["navegador_atualizador"]["total"], 6)
        self.assertEqual(report["escopos"]["navegador"]["outras"], 1)
        self.assertIn("src/smoke.rs", report["excluidos"])
        self.assertIn("core/package.blood", report["excluidos"])
        self.assertEqual(report["arquivos"]["src/blood.rs"]["rust"], 1)

    def test_interleaved_tests_and_nested_comments_do_not_hide_production(self):
        self.put("core/flow.blood", '''namespace walden
/* a /* nested */ comment */
test "braces { } and a quote \\" here" {
   if true { assert "}".len() == 1 }
}
pub fn after() -> bool { true } // stays
test "next" { assert true } pub fn same_line() { }
''')
        self.put("src/mixed.rs", '''#[cfg(test)]
mod interaction_tests;
#[cfg(not(test))]
pub fn address<'a>(s: &'a str) -> &'a str {
    /* nested /* comment */
       end */ let _ = "https://walden.invalid";
    s
}
#[test]
#[ignore = "non-production"]
fn separate() {
    let _ = br##" } "# } // "##;
    let _ = '}';
}
#[cfg ( test )] mod nested { fn example() { } }
fn after() { let _ = "#[test]"; }
#[test] fn test_a() {} pub fn still_here() {}
''')
        files = medir(self.root)["arquivos"]
        self.assertEqual(files["core/flow.blood"]["blood"], 3)
        self.assertEqual(files["core/flow.blood"]["testes"], 3)
        self.assertEqual(files["src/mixed.rs"]["rust"], 7)
        self.assertEqual(files["src/mixed.rs"]["testes"], 9)

    def test_rust_instrumentation_preserves_struct_end_and_production_neighbors(self):
        self.put("src/scene.rs", '''struct Scene {
    pub batch: Batch,
    #[cfg(test)]
    pub(crate) plans: usize,
    #[cfg(test)] builds: usize, pub live: bool,
    #[cfg(test)]
    pub(crate) interactions: usize,
}
fn prepare() {
    #[cfg(test)]
    { if active() { track(); } }
    render();
}
''')
        row = medir(self.root)["arquivos"]["src/scene.rs"]
        self.assertEqual(row["linhas_teste"], [3, 4, 6, 7, 10, 11])
        self.assertEqual(row["rust"], 7)

    def test_rust_nested_field_types_and_last_fields_without_comma(self):
        self.put("src/fields.rs", '''struct View<'a> {
    #[allow(dead_code)] #[cfg(all(test, windows))]
    pub(in crate::ui) r#type: std::collections::HashMap<
        &'a str, Vec<(fn(u8, u8) -> Result<u8, E>, [u8; 8])>>,
    #[cfg(any(test, windows))]
    live: Option<(A, B)>,
    #[cfg(test)] last: Buffer<{ 1 + 2 }, u8>
}
struct Pair(
    #[cfg(test)] pub(crate) Result<(A, B), E>,
    pub bool,
    #[cfg(test)] (u8, u16)
);
''')
        row = medir(self.root)["arquivos"]["src/fields.rs"]
        self.assertEqual(row["linhas_teste"], [2, 3, 4, 7, 10, 12])
        self.assertEqual(row["rust"], 7)

    def test_rust_field_blocks_do_not_change_function_or_patch_boundaries(self):
        self.put("src/prepare.rs", '''#[cfg(test)] fn helper<A, B>(a: A, b: B)
where A: Copy, B: Copy,
{ if n < 2 { probe(); } }
#[cfg(test)] type Table = Map<Key, Value>;
fn prepare() {
    let view = View {
        #[cfg(test)] plans: { track(); 0 },
        live: render(),
    };
    #[cfg(test)] { record(); } commit();
}
''')
        self.put("scripts/motor.py", r'''PATCH = {"view.rs": [("live: bool,", "#[cfg(test)] debug: Map<A, B>,\nlive: bool,\nkey: u8,")]}''')
        files = medir(self.root)["arquivos"]
        self.assertEqual(files["src/prepare.rs"]["linhas_teste"], [1, 2, 3, 4, 7])
        self.assertEqual(files["src/prepare.rs"]["rust"], 6)
        self.assertEqual(files["scripts/motor.py"]["rust"], 1)

    def test_rust_field_literals_and_nested_comparisons(self):
        self.put("src/values.rs", '''fn view() {
    let view = View {
        #[cfg(test)] ch: '}',
        #[cfg(test)] label: r#"hidden }, # fake"#,
        #[cfg(test)] small: { if a < b { 1 } else { 2 } },
        live: render(),
    };
}''')
        row = medir(self.root)["arquivos"]["src/values.rs"]
        self.assertEqual(row["linhas_teste"], [3, 4, 5])
        self.assertEqual(row["rust"], 5)

    def test_broken_rust_fields_stop_the_report(self):
        for field in ("", "Vec<(A, B)", "(A, B]", "usize;", "u8 live: u8", "u8)"):
            with self.subTest(field=field):
                self.put("src/broken.rs", "struct View { #[cfg(test)] plans: " + field + ", next: u8, }")
                with self.assertRaisesRegex(ValueError, "src/broken.rs"):
                    medir(self.root)
        # Um '<' ambíguo não pode ocultar o próximo campo de produção.
        for rust in ("struct View { #[cfg(test)] plans: usize,",
                     "struct View { #[cfg(test)] x: Map<A, live: Vec<u8>>, }",
                     "fn f() { View { #[cfg(test)] x: a < b, live: render() > 0, } }"):
            with self.subTest(rust=rust):
                self.put("src/broken.rs", rust)
                with self.assertRaisesRegex(ValueError, "src/broken.rs"):
                    medir(self.root)
        self.put("src/broken.rs", "struct View { #[cfg(test)] plans: usize")
        out, err = StringIO(), StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            self.assertEqual(main(["--root", str(self.root), "--json"]), 2)
        self.assertEqual(out.getvalue(), "")
        self.assertIn("src/broken.rs", err.getvalue())

    def test_web_snippets_keep_one_vote_per_line_even_after_moves(self):
        self.put("src/moved/float.rs", '''const SCRIPT: &str = r##"(() => {
  const el = document.querySelector("video");
  el.style.cssText = 'width:100%';
})()"##;
send(b"<main>Demo</main>"); send(b"document.title='ok'");
let url = "https://example.invalid";
let normal = "document.pdf";
#[test] fn html() { run("<html>fake</html>"); }
''')
        self.put("core/web.blood", 'let js = "window.getSelection()"\n')
        files = medir(self.root)["arquivos"]
        moved = files["src/moved/float.rs"]
        self.assertEqual((moved["total"], moved["rust"], moved["web"]), (7, 2, 5))
        self.assertEqual(moved["linhas_web"], [1, 2, 3, 4, 5])
        self.assertEqual(files["core/web.blood"]["blood"], 0)
        self.assertEqual(files["core/web.blood"]["web"], 1)

    def test_motor_changes_are_measured_statically_without_context_or_duplicate_gate(self):
        self.put("scripts/motor.py", '''raise AssertionError("must never be executed")
CONFIG_PATCH = {"Cargo.toml": [("old", "new")]}
NET_PATCH = CONFIG_PATCH | {"loader.rs": [("begin\\nend", "begin\\n// ignored\\nwork();\\nend")]}
ANCHOR = "current"
PATCH = {"xhr.rs": [
    (ANCHOR + tail, "drop();" + tail) for tail in ("\\nfinish()", "\\n// keep")
] + [("remove();", "")]}
''')
        self.put("scripts/quadros.py", '''from pathlib import Path
GATE = Path(__file__).with_name("frame_gate.rs").read_text(encoding="utf-8")
API_PATCH = {"lib.rs": [("a", GATE + "a")]}
API_PATCH["lib.rs"].extend([("a", "a\\nb")])
API_PATCH["lib.rs"].append(("b", "x\\nb"))
API_PATCH["Cargo.toml"] = [("1", "2")]
''')
        self.put("scripts/frame_gate.rs", "// separate source\nfn gate() {\n}\n")
        result = medir(self.root)
        files = result["arquivos"]
        self.assertEqual(files["scripts/motor.py"]["rust"], 3)
        self.assertEqual(files["scripts/quadros.py"]["rust"], 2)
        self.assertEqual(files["scripts/frame_gate.rs"]["rust"], 2)
        self.assertEqual(result["escopos"]["motor"]["total"], 7)
        self.assertEqual(result["escopos"]["produto"]["total"], 11)
        self.assertEqual(result["escopos"]["produto"]["blood_rust"], 11)

    def test_cli_json_is_reproducible_and_incomplete_input_fails(self):
        args = ["--root", str(self.root), "--json"]
        output = StringIO()
        with redirect_stdout(output):
            self.assertEqual(main(args), 0)
        self.assertEqual(json.loads(output.getvalue()), medir(self.root))
        self.assertNotIn(str(self.root), output.getvalue())
        self.put("scripts/motor.py", 'PATCH = {"x.rs": [("anchor", fetch_new_patch())]}')
        output, error = StringIO(), StringIO()
        with redirect_stdout(output), redirect_stderr(error):
            self.assertNotEqual(main(args), 0)
        self.assertFalse(output.getvalue())
        self.assertIn("motor.py", error.getvalue())

    def test_entire_product_uses_all_languages_at_both_sides_of_half(self):
        self.put("src/site.css", "footer { color: red; }\n")
        self.put("core/policy.blood", "a\nb\nc\nd\n")
        tie = medir(self.root)["escopos"]["produto"]
        self.assertEqual(tie["percentuais"]["blood"], 50)
        self.assertEqual(tie["saldo_blood"], 0)
        self.assertFalse(tie["maioria_blood"])
        self.put("core/tab.blood", "fn active() {}\n")
        self.assertTrue(medir(self.root)["escopos"]["produto"]["maioria_blood"])
        self.put("ffi/src/extra.rs", 'pub extern "C" fn extra() {}\n')
        self.put("updater/core/check.blood", "fn should_check() {}\n")
        self.put("ffi/src/helpers.rs", "pub fn helper() {}\n")
        current = medir(self.root)["escopos"]
        self.assertEqual(current["atualizador"]["blood"], 1)
        self.assertEqual(current["produto"]["rust"], 5)
        self.assertFalse(current["produto"]["maioria_blood"])

    def test_product_scope_sixty_percent_uses_integers_and_exact_sixty_passes(self):
        # 599/1000 é 59,9% e arredonda para 60 como percentual inteiro, mas
        # 5 * 599 = 2995 e 3 * 1000 = 3000, então a regra inteira reprova.
        self.put("core/policy.blood", "\n".join(f"fn b{i}() {{}}" for i in range(599)) + "\n")
        self.put("src/main.rs", "\n".join(f"fn r{i}() {{}}" for i in range(399)) + "\n")
        below = medir(self.root)["escopos"]["produto"]
        self.assertEqual((below["blood"], below["total"]), (599, 1000))
        self.assertEqual(below["cinco_blood"], 2995)
        self.assertEqual(below["tres_total"], 3000)
        self.assertEqual(below["percentuais"]["blood"], 59.9)
        self.assertFalse(below["meta_60"])
        self.assertTrue(below["maioria_blood"])
        self.put("core/policy.blood", "\n".join(f"fn b{i}() {{}}" for i in range(600)) + "\n")
        self.put("src/main.rs", "\n".join(f"fn r{i}() {{}}" for i in range(398)) + "\n")
        exact = medir(self.root)["escopos"]["produto"]
        self.assertEqual((exact["blood"], exact["total"]), (600, 1000))
        self.assertEqual(exact["cinco_blood"], 3000)
        self.assertEqual(exact["tres_total"], 3000)
        self.assertTrue(exact["meta_60"])
        for name in ("core/schedule_test.blood", "src/interaction_tests.rs", "src/smoke.rs",
                     "bench/plot.html", "scripts/not_a_bridge.py"):
            self.put(name, "\n".join("excluded" for _ in range(50)) + "\n")
        still = medir(self.root)["escopos"]["produto"]
        self.assertEqual((still["blood"], still["total"], still["meta_60"]), (600, 1000, True))
        output, verdict = StringIO(), StringIO()
        with redirect_stdout(output), redirect_stderr(verdict):
            self.assertEqual(main(["--raiz", str(self.root), "--resumo"]), 0)
        printed = json.loads(output.getvalue())["produto"]
        self.assertTrue(printed["meta_60"])
        self.assertEqual(printed["cinco_blood"], 5 * printed["blood"])
        self.assertEqual(printed["tres_total"], 3 * printed["total"])
        self.assertIn("produto 5 * blood >= 3 * total: true", verdict.getvalue())
        self.assertIn("5 * 600 = 3000", verdict.getvalue())
        self.assertIn("3 * 1000 = 3000", verdict.getvalue())
        self.put("core/policy.blood", "\n".join(f"fn b{i}() {{}}" for i in range(599)) + "\n")
        self.put("src/main.rs", "\n".join(f"fn r{i}() {{}}" for i in range(399)) + "\n")
        output, verdict = StringIO(), StringIO()
        with redirect_stdout(output), redirect_stderr(verdict):
            self.assertEqual(main(["--raiz", str(self.root), "--resumo"]), 0)
        self.assertFalse(json.loads(output.getvalue())["produto"]["meta_60"])
        self.assertIn("produto 5 * blood >= 3 * total: false", verdict.getvalue())

    def test_comment_only_lines_in_other_languages_and_web_literals(self):
        self.put("src/site.html", "<!-- header\nfooter -->\n<p>ok</p>\n")
        self.put("src/bridge.py", "# bridge\nprefix = '#'\n")
        self.put("src/style.css", "/* header */\nbody { color: red; }\n")
        self.put("src/worker.js", "const a = '/*';\n// ignored\nstart();\n")
        self.put("src/player.rs", '''let code = r#"(() => {
    // ignored in the script
    document.play();
})()"#;
let label = r#"not a script
// still text"#;
''')
        counts = medir(self.root)["arquivos"]
        self.assertEqual(counts["src/site.html"]["web"], 1)
        self.assertEqual(counts["src/bridge.py"]["outras"], 1)
        self.assertEqual(counts["src/style.css"]["web"], 1)
        self.assertEqual(counts["src/worker.js"]["web"], 2)
        self.assertEqual(counts["src/player.rs"]["web"], 3)
        self.assertEqual(counts["src/player.rs"]["rust"], 2)

    def test_unrecognized_patch_changes_must_not_silently_lower_the_total(self):
        for text in (
            "replacement_plan = load_changes()",
            "PATCH = {}\nPATCH.update(unknown)",
            "PATCH = {}\nPATCH['code.rs'] += build_pairs()",
            "PATCH = {**other_patches}",
            'PATCH = {"x.rs": [("a", "b") for _ in paths()]}',
            'PATCH = {"x.rs": [("a", "b")]}\nPATCH["x.rs"] = []',
        ):
            with self.subTest(text=text):
                self.put("scripts/motor.py", text)
                with self.assertRaisesRegex(ValueError, "motor.py"):
                    medir(self.root)

    def test_nonproduction_input_is_not_mistaken_for_a_valid_zero(self):
        for broken in ('#[cfg(test)] mod unfinished {', '/* not closed', 'let tag = r###"raw"#;'):
            with self.subTest(broken=broken):
                self.put("src/problem.rs", broken)
                with self.assertRaisesRegex(ValueError, "src/problem.rs"):
                    medir(self.root)

    def test_unused_separate_snippet_not_counted_as_engine_code(self):
        self.put("scripts/quadros.py", '''GATE = Path(__file__).with_name("frame_gate.rs").read_text(encoding="utf-8")
API_PATCH = {"paint.rs": [("reuse", "reuse")]}
''')
        self.put("scripts/frame_gate.rs", "fn unused() {}\n")
        report = medir(self.root)
        self.assertNotIn("scripts/frame_gate.rs", report["arquivos"])
        self.assertEqual(report["escopos"]["motor"]["total"], 1)

    def test_per_file_evidence_tracks_contents_and_ignores_windows_line_endings(self):
        self.put("src/change.rs", "a\n#[test]\nfn old() {}\nb\n")
        first = medir(self.root)["arquivos"]
        row = first["src/change.rs"]
        self.assertEqual(row["linhas_teste"], [2, 3])
        self.assertEqual(row["total"], 2)
        self.assertEqual(len(row["sha256_lf"]), 64)
        (self.root / "src/change.rs").write_bytes(b"a\n#[test]\nfn old() {}\nb\n")
        self.assertEqual(first, medir(self.root)["arquivos"])
        self.put("src/change.rs", "a\n#[test]\nfn old() {}\nc\n")
        modified = medir(self.root)["arquivos"]["src/change.rs"]
        self.assertNotEqual(row["sha256_lf"], modified["sha256_lf"])
        self.assertEqual(modified["total"], 2)
        self.assertIn("sha256_lf", first["scripts/motor.py"])

    def test_cfg_requiring_tests_is_excluded_but_an_alternative_is_not(self):
        self.put("src/conditions.rs", '''#[cfg(all(windows, test))]
fn only_test() {}
#[cfg(any(windows, test))]
fn live_windows() {}
#[cfg_attr(test, allow(dead_code))]
fn production() {}
''')
        self.put("src/only_debug.rs", "#![cfg(test)]\nuse super::*;\nfn helper() {}\n")
        files = medir(self.root)["arquivos"]
        self.assertEqual(files["src/conditions.rs"]["rust"], 4)
        self.assertEqual(files["src/only_debug.rs"]["rust"], 0)

    def test_missing_unclassified_and_invalid_inputs_never_give_a_partial_report(self):
        with self.assertRaisesRegex(ValueError, "Missing source folder"):
            medir(self.root / "missing")
        self.put("src/new.unknown", "unknown language")
        with self.assertRaisesRegex(ValueError, "new.unknown"):
            medir(self.root)
        (self.root / "src/new.unknown").unlink()
        (self.root / "core/policy.blood").write_bytes(b"\xff\xfe")
        with self.assertRaisesRegex(ValueError, "policy.blood"):
            medir(self.root)

    def test_summary_is_the_same_audit_with_only_scope_totals(self):
        output = StringIO()
        with redirect_stdout(output):
            self.assertEqual(main(["--raiz", str(self.root), "--resumo"]), 0)
        report = medir(self.root)
        self.assertEqual(report["escopo_meta"], "produto")
        self.assertEqual(json.loads(output.getvalue()), report["escopos"])

    def test_extracted_web_assets_and_external_bridge_sources_remain_in_scope(self):
        self.put("assets/injected.js", "window.run();\n")
        self.put("assets/logo.svg", "<svg/>\n")
        self.put("ffi/native.c", "int version() { return 1; }\n")
        self.put("updater/ffi/bridge.h", "int version();\n")
        self.put("Walden.html", "prototype\n")
        report = medir(self.root)
        self.assertEqual(report["escopos"]["navegador"]["web"], 1)
        self.assertEqual(report["escopos"]["produto"]["outras"], 2)
        self.assertEqual(report["escopos"]["atualizador"]["outras"], 1)
        self.assertNotIn("assets/logo.svg", report["arquivos"])


if __name__ == "__main__":
    unittest.main()
