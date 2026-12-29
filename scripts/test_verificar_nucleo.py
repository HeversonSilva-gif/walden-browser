"""Casos sintéticos em memória. Não carregam os fontes nem os binários do Walden."""
import io
import json
import unittest
from contextlib import redirect_stdout, redirect_stderr
from unittest.mock import patch

if __package__:
    from . import verificar_nucleo as qa
else:
    import verificar_nucleo as qa


BLOOD = '@export("walden_run_v2") pub fn run() { middle() }\npriv fn middle() {}'
RUST = 'fn run() { unsafe { ffi::walden_run_v2() } }'
IMPORTS = """Dump of file sample.exe
  Section contains the following imports:

    other.dll
                  1 walden_ignore
    WALDEN_CORE.DLL
         140000000 Import Address Table
                  A walden_run_v2
                  B blood_last_trap_code
    user32.dll
                  C walden_other
"""
EXPORTS = """Dump of file walden_core.dll
    ordinal hint RVA      name
          1    0 00001000 walden_run_v2
          2    1 00002000 blood_last_trap_code
  Summary
"""


def project(blood=BLOOD, rust=RUST, **other):
    return {"core/lib.blood": blood, "src/model.rs": rust, **other}


def alerts(result):
    return {(a["codigo"], a["nome"]) for a in result["alertas"]}


class Reachability(unittest.TestCase):
    def test_transitive_path_export_rename_and_cycles(self):
        sources = project(BLOOD.replace("middle() {}", "middle() { leaf() }"),
                          **{"core/other.blood": "priv fn leaf() { middle() }"})
        result = qa.verificar(sources)
        self.assertEqual(alerts(result), set())
        self.assertEqual(result["funcoes"]["leaf"]["caminho"], ["run", "middle", "leaf"])
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust"], ["src/model.rs:1"])
        self.assertIsNone(result["imports"])
        self.assertIsNone(result["exports"])

    def test_test_only_abi_is_not_a_test_only_implementation(self):
        blood = BLOOD.replace("priv fn middle", '@export("walden_middle") pub fn middle')
        rust = RUST + "\n#[cfg(test)] pub fn check() { ffi::walden_middle() }"
        result = qa.verificar(project(blood, rust))
        self.assertEqual(alerts(result), {("ABI_SO_TESTE", "walden_middle")})
        self.assertEqual(result["funcoes"]["middle"]["uso"], "producao")
        self.assertEqual(result["simbolos"]["walden_middle"]["rust_testes"], ["src/model.rs:2"])

    def test_test_roots_do_not_count_uninvoked_helpers_or_test_files(self):
        blood = BLOOD + """
            priv fn only_test() { inner() }
            priv fn inner() {}
            test "mix { }" { only_test() }
            priv fn dead() {}
            priv fn other() {}
        """
        sources = project(blood, **{
            "core/package.blood": 'Package { name: "walden" }',
            "core/manual_test.blood": 'priv fn helper() { other() } test "b" { helper() }',
            "core/more_tests.blood": 'priv fn unused() { dead() }',
        })
        result = qa.verificar(sources)
        self.assertEqual(alerts(result), {("FUNCAO_SO_TESTE", name)
                                         for name in ("only_test", "inner", "other")} |
                         {("SEM_CHAMADA", "dead")})
        self.assertNotIn("helper", result["funcoes"])
        self.assertNotIn("unused", result["funcoes"])

    def test_orphan_cycle_and_unused_export(self):
        result = qa.verificar(project(BLOOD + """
            @export("walden_unused") pub fn unused() { left() }
            priv fn left() { right() } priv fn right() { left() }
        """))
        self.assertIn(("ABI_SEM_CHAMADA", "walden_unused"), alerts(result))
        self.assertEqual(result["funcoes"]["unused"]["uso"], "sem_chamada")
        self.assertEqual(result["funcoes"]["right"]["uso"], "sem_caminho")

    def test_rust_tests_smoke_and_real_code_after_attributes(self):
        extra = {"src/smoke.rs": RUST, "src/interaction_tests.rs": RUST,
                 "src/tests/helper.rs": RUST, "src/feature_test.rs": RUST,
                 "src/nested/inner.rs": "#![cfg(test)]\n" + RUST}
        rust = """
            #[cfg(test)] mod checks { fn f() { unsafe { ffi::walden_run_v2() }; } }
            #[test] #[ignore] fn g() { ffi::walden_run_v2() }
            #[cfg(all(windows, test))] fn h() { ffi::walden_run_v2() }
            #[cfg(not(test))] fn live() { ffi::walden_missing() }
        """
        result = qa.verificar(project(BLOOD, rust, **extra))
        self.assertEqual(len(result["simbolos"]["walden_run_v2"]["rust_testes"]), 8)
        self.assertIn(("ABI_SO_TESTE", "walden_run_v2"), alerts(result))
        self.assertIn(("FUNCAO_SO_TESTE", "middle"), alerts(result))
        self.assertIn(("RUST_SEM_EXPORT", "walden_missing"), alerts(result))

    def test_rust_instrumentation_fields_and_blocks_leave_live_calls(self):
        rust = '''struct Scene {
    #[cfg(test)]
    pub(crate) plans: usize,
    #[cfg(test)] builds: usize, pub live: bool,
    #[cfg(test)] pub(crate) interactions: usize,
}
fn prepare() {
    #[cfg(test)]
    { if active() { ffi::walden_run_v2(); } }
    ffi::walden_run_v2();
}'''
        result = qa.verificar(project(rust=rust), IMPORTS, EXPORTS)
        self.assertEqual(alerts(result), set())
        symbol = result["simbolos"]["walden_run_v2"]
        self.assertEqual(symbol["rust"], ["src/model.rs:10"])
        self.assertEqual(symbol["rust_testes"], ["src/model.rs:9"])
        regions = qa.rust_regions({"src/model.rs": qa.mask(rust)})["src/model.rs"]
        self.assertEqual([rust[a:b].strip() for a, b in regions], [
            "#[cfg(test)]\n    pub(crate) plans: usize,", "#[cfg(test)] builds: usize,",
            "#[cfg(test)] pub(crate) interactions: usize,",
            "#[cfg(test)]\n    { if active() { ffi::walden_run_v2(); } }"])

    def test_rust_field_ranges_handle_generic_types_tuples_and_optional_comma(self):
        for owner, field, close in (
            ("struct View {", "pub(in crate::ui) r#type: Map<Key, Vec<(A, B)>>", "}"),
            ("struct View {", "probe: fn(u8, u8) -> Result<[u8; 2], Error>", "}"),
            ("struct View {", "data: Buffer<{ 1 + 2 }, u8>", "}"),
            ("struct View(", "pub(crate) Result<(A, B), Error>", ");"),
            ("struct View(", "(usize, usize)", ");"),
        ):
            for sep in ("", ","):
                with self.subTest(field=field, sep=sep):
                    expected = "#[allow(dead_code)] #[cfg(test)] " + field + sep
                    rust = owner + expected + close + "\n" + RUST
                    [(a, b)] = qa.rust_regions({"v.rs": qa.mask(rust)})["v.rs"]
                    self.assertEqual(rust[a:b], expected)
                    result = qa.verificar(project(rust=rust))
                    self.assertEqual(result["simbolos"]["walden_run_v2"]["rust"], ["src/model.rs:2"])

    def test_rust_fields_distinguish_initializers_items_and_production_on_same_line(self):
        rust = '''#[cfg(test)] fn helper<A, B>(a: A, b: B)
where A: Copy, B: Copy,
{ if n < 2 { ffi::walden_run_v2(); } }
#[cfg(test)] type Table = Map<Key, Value>;
fn view() {
    let v = View {
        #[cfg(test)] plans: { ffi::walden_run_v2(); 0 }, live: ffi::walden_run_v2(),
        #[cfg(any(windows, test))] present: ffi::walden_run_v2(),
    };
    #[cfg(test)] { ffi::walden_run_v2(); } ffi::walden_run_v2();
}'''
        result = qa.verificar(project(rust=rust))
        self.assertEqual(alerts(result), set())
        symbol = result["simbolos"]["walden_run_v2"]
        self.assertEqual(symbol["rust"], [f"src/model.rs:{n}" for n in (7, 8, 10)])
        self.assertEqual(symbol["rust_testes"], [f"src/model.rs:{n}" for n in (3, 7, 10)])

    def test_rust_field_literals_and_nested_comparisons(self):
        rust = '''fn view() {
    let view = View {
        #[cfg(test)] ch: '}',
        #[cfg(test)] label: r#"hidden }, ffi::walden_bad()"#,
        #[cfg(test)] small: { if a < b { ffi::walden_run_v2() } else { 2 } },
        live: ffi::walden_run_v2(),
    };
}'''
        result = qa.verificar(project(rust=rust))
        self.assertEqual(alerts(result), set())
        symbol = result["simbolos"]["walden_run_v2"]
        self.assertEqual(symbol["rust"], ["src/model.rs:6"])
        self.assertEqual(symbol["rust_testes"], ["src/model.rs:5"])

    def test_broken_rust_fields_stop_the_report(self):
        for field in ("", "Vec<(A, B)", "(A, B]", "usize;", "u8 live: u8", "u8)"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                qa.verificar(project(rust="struct View { #[cfg(test)] plans: " + field + ", next: u8, }"))
        # Um '<' ambíguo não pode ocultar o próximo campo de produção.
        for rust in ("struct View { #[cfg(test)] plans: usize,",
                     "struct View { #[cfg(test)] x: Map<A, live: Vec<u8>>, }",
                     "fn f() { View { #[cfg(test)] x: a < b, live: ffi::walden_run_v2() > 0, } }"):
            with self.subTest(rust=rust), self.assertRaises(ValueError):
                qa.verificar(project(rust=rust))
        broken = project(rust="struct View { #[cfg(test)] plans: usize")
        out, err = io.StringIO(), io.StringIO()
        with patch.object(qa, "read_sources", return_value=broken), redirect_stdout(out), redirect_stderr(err):
            self.assertEqual(qa.main(["--json"]), 2)
        self.assertEqual(out.getvalue(), "")
        self.assertIn("Análise incompleta", err.getvalue())

    def test_comments_literals_types_and_declarations_are_not_calls(self):
        blood = BLOOD + r'''
            // @export("walden_fake") pub fn fake() {}
            priv fn no_call() {}
            priv fn text() { let s = "no_call() \" }" /* no_call() */ }
        '''
        rust = RUST + r'''
            /* ffi::walden_bad() /* nested */ */
            pub type Row = ffi::walden_Row;
            extern "C" { fn walden_decl(); }
            fn more<'a>(c: &'a str) {
                let _ = r##"ffi::walden_bad() } "##;
                let _ = b"ffi::walden_bad()"; let _ = '}';
                foo.walden_method(); // ffi::walden_bad()
            }
        '''
        result = qa.verificar(project(blood, rust))
        self.assertEqual(set(result["simbolos"]), {"walden_run_v2"})
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "no_call"), ("SEM_CHAMADA", "text")})

    def test_aliases_and_partial_evidence(self):
        alias = "use super::ffi::{walden_run_v2 as launch, walden_Row}; fn f(){ launch(); }"
        self.assertEqual(alerts(qa.verificar(project(rust=alias))), set())
        result = qa.verificar(project(rust="fn f() { let callback = ffi::walden_run_v2; }"))
        self.assertEqual(alerts(result), {("REFERENCIA_INDIRETA", "walden_run_v2")})
        self.assertEqual(result["funcoes"]["middle"]["uso"], "incerto")

    def test_private_rust_name_and_test_alias_do_not_create_a_production_entry(self):
        rust = """
            fn walden_run_v2() {}
            fn local() { walden_run_v2(); launch(); }
            #[cfg(test)] mod checks {
                use super::ffi::walden_run_v2 as launch;
                #[test] fn test() { launch(); }
            }
        """
        result = qa.verificar(project(rust=rust))
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust"], [])
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust_testes"], ["src/model.rs:6"])
        self.assertEqual(result["funcoes"]["run"]["uso"], "teste")

    def test_nested_test_module_and_prod_alias_in_tests(self):
        sources = project(rust="#[cfg(test)] mod probes;",
                          **{"src/model/probes.rs": RUST,
                             "src/other.rs": "use ffi::walden_run_v2 as go; #[test] fn f(){ go() }"})
        result = qa.verificar(sources)
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust"], [])
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust_testes"],
                         ["src/model/probes.rs:1", "src/other.rs:1"])

    def test_rust_types_do_not_forge_missing_exports(self):
        rust = RUST + """
            use ffi::{walden_Index as Index, walden_Row};
            fn f() { let _ = Index(1); let _ = ffi::walden_Row(2); }
        """
        self.assertEqual(alerts(qa.verificar(project(rust=rust))), set())

    def test_nested_comments_and_raw_strings_do_not_hide_the_next_call(self):
        rust = r'''fn probe() {
            /* " { /* ffi::walden_bad() */ } */
            let s = br###"" // " # "###; let quote = "}" ;
            ffi /* one */ :: walden_run_v2 /* two */ ();
        }'''
        result = qa.verificar(project(rust=rust))
        self.assertEqual(alerts(result), set())
        self.assertEqual(result["simbolos"]["walden_run_v2"]["rust"], ["src/model.rs:4"])

    def test_only_real_test_roots_count_and_blood_methods_do_not_link(self):
        blood = BLOOD.replace("middle() }", "v.middle() }") + ' test "x" { middle() }'
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("FUNCAO_SO_TESTE", "middle")})

    def test_ambiguous_or_malformed_inputs_fail_visibly(self):
        for extra in ('@export("walden_run_v2") pub fn other() {}', 'priv fn run() {}',
                      '/* open', 'test "unfinished" {', '@export("walden_bad")'):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                qa.verificar(project(BLOOD + "\n" + extra))


class BloodMethods(unittest.TestCase):
    def test_visual_pen_across_files_and_method_to_method(self):
        entry = '''@export("walden_run_v2") pub fn run() {
            let pen = VisualPen {}
            pen.plate()
            draw(mut pen)
        }
        priv fn draw(mut p: VisualPen) { p.icon() }
        '''
        methods = '''priv fn VisualPen.plate(mut pen: VisualPen) { pen.span() }
        priv fn VisualPen.icon(mut pen: VisualPen) { pen.span() }
        priv fn VisualPen.span(mut pen: VisualPen) { finish() }
        priv fn finish() {}
        '''
        result = qa.verificar(project(entry, **{"core/pen.blood": methods}), IMPORTS, EXPORTS)
        self.assertEqual(alerts(result), set())
        self.assertEqual(set(result["simbolos"]), {"walden_run_v2"})
        self.assertEqual(result["imports"], result["exports"])
        usage = result["funcoes"]
        self.assertEqual(usage["VisualPen.icon"]["caminho"], ["run", "draw", "VisualPen.icon"])
        self.assertEqual(usage["VisualPen.plate"]["evidencia"], "core/lib.blood:3")
        self.assertEqual(usage["VisualPen.span"]["evidencia"], "core/pen.blood:1")
        self.assertEqual(usage["finish"]["caminho"], ["run", "VisualPen.plate", "VisualPen.span", "finish"])

    def test_unused_private_method_and_disconnected_recursion(self):
        result = qa.verificar(project(BLOOD + '''
            priv fn Pen.never(p: Pen) {}
            priv fn Pen.a(p: Pen) { p.b() }
            priv fn Pen.b(p: Pen) { p.a() }
        '''))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "Pen.never"),
                                         ("SEM_CAMINHO", "Pen.a"), ("SEM_CAMINHO", "Pen.b")})

    def test_only_test_roots_and_their_helpers_reach_methods(self):
        blood = BLOOD + '''
            priv fn Pen.probe(mut p: Pen) { p.read() }
            priv fn Pen.read(p: Pen) {}
            priv fn Pen.also(p: Pen) {}
            test "inline" { let p: Pen = make() p.also() }
        '''
        tests = '''priv fn Factory.test_helper(f: Factory) {
            let item = Pen {}
            item.probe()
        }
        test "external" { let factory = Factory {} factory.test_helper() }
        '''
        result = qa.verificar(project(blood, **{"core/extra_tests.blood": tests}))
        self.assertEqual(alerts(result), {("FUNCAO_SO_TESTE", "Pen." + name)
                                         for name in ("probe", "read", "also")})
        self.assertNotIn("Factory.test_helper", result["funcoes"])
        self.assertEqual(result["funcoes"]["Pen.read"]["caminho"],
                         ["Factory.test_helper", "Pen.probe", "Pen.read"])

    def test_qualified_names_scope_and_free_function_are_independent(self):
        blood = '''@export("walden_run_v2") pub fn run(p: Left) {
            if true { let p = Right {} p.paint() }
            p.paint()
            let q = p
            q.emit()
        }
        priv fn Left.paint(mut x: Left) { x.finish() }
        priv fn Right.paint(mut x: Right) {}
        priv fn Left.finish(x: Left) {}
        priv fn Right.finish(x: Right) {}
        priv fn Left.emit(x: Left) {}
        priv fn Right.emit(x: Right) {}
        priv fn paint() {}
        test "other" { let p = Right {} p.finish() }
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "paint"),
                                         ("SEM_CHAMADA", "Right.emit"),
                                         ("FUNCAO_SO_TESTE", "Right.finish")})
        self.assertEqual(result["funcoes"]["Left.finish"]["caminho"],
                         ["run", "Left.paint", "Left.finish"])

    def test_unknown_receiver_reports_candidates_and_propagates_uncertainty(self):
        blood = '''@export("walden_run_v2") pub fn run() {
            let candidate = unknown()
            candidate.paint()
        }
        priv fn Left.paint(mut x: Left) { x.finish() }
        priv fn Left.finish(x: Left) {}
        priv fn Right.paint(mut x: Right) { other() }
        priv fn other() {}
        test "known only here" { let r = Right {} r.paint() }
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("METODO_AMBIGUO", "candidate.paint")})
        for name in ("Left.paint", "Right.paint", "Left.finish", "other"):
            self.assertEqual(result["funcoes"][name]["uso"], "incerto")
        detail = result["alertas"][0]["detalhe"]
        for text in ("core/lib.blood:3", "Left.paint", "Right.paint"):
            self.assertIn(text, detail)

    def test_external_type_comments_strings_and_unknown_receiver(self):
        blood = '''@export("walden_run_v2") pub fn run(p: External) {
            p.draw()
            // let real = Local {} real.draw()
            let text = "fake.draw()"
            let item = opaque()
            item.inspect()
        }
        priv fn Local.draw(p: Local) {}
        priv fn Local.inspect(p: Local) {}
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "Local.draw"),
                                         ("RECEPTOR_INDETERMINADO", "item.inspect")})
        self.assertEqual(result["funcoes"]["Local.inspect"]["uso"], "incerto")

    def test_direct_type_call_and_repeated_qualified_declaration(self):
        blood = '''@export("walden_run_v2") pub fn run() { Painter . draw() }
            priv fn Painter . draw() {}
            priv fn Other.draw() {}
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "Other.draw")})
        with self.assertRaisesRegex(ValueError, r"Painter\.draw"):
            qa.verificar(project(blood + " priv fn Painter.draw() {}"))

    def test_loop_binding_masks_an_outer_parameter_and_then_expires(self):
        blood = '''@export("walden_run_v2") pub fn run(p: Left, rows: [Right]) {
            for p in rows { p.draw() }
            p.emit()
        }
        priv fn Left.draw(x: Left) {}
        priv fn Right.draw(x: Right) {}
        priv fn Left.emit(x: Left) {}
        priv fn Right.emit(x: Right) {}
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "Left.draw"), ("SEM_CHAMADA", "Right.emit")})
        self.assertEqual(result["funcoes"]["Right.draw"]["uso"], "producao")

    def test_declared_factory_and_method_results_select_the_right_type(self):
        blood = '''@export("walden_run_v2") pub fn run() {
            let first = make()
            let second = first.convert()
            let third = Right.new()
            first.paint()
            second.draw()
            third.show()
        }
        priv fn make() -> Left { Left {} }
        priv fn Left.convert(x: Left) -> Right { Right {} }
        priv fn Right.new() -> Right { Right {} }
        priv fn Left.paint(x: Left) {}
        priv fn Left.draw(x: Left) {}
        priv fn Right.draw(x: Right) {}
        priv fn Right.show(x: Right) {}
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("SEM_CHAMADA", "Left.draw")})
        self.assertEqual(result["funcoes"]["Right.draw"]["uso"], "producao")

    def test_unsupported_chain_never_inherits_the_first_result_or_a_field_name(self):
        blood = '''@export("walden_run_v2") pub fn run(child: Left) {
            let x = make().unknown()
            x.paint()
            holder.child.paint()
        }
        priv fn make() -> Left { Left {} }
        priv fn Left.paint(x: Left) {}
        priv fn Right.paint(x: Right) {}
        '''
        result = qa.verificar(project(blood))
        for name in ("Left.paint", "Right.paint"):
            self.assertEqual(result["funcoes"][name]["uso"], "incerto")
        self.assertEqual(len(result["alertas"]), 2)
        self.assertTrue(all(a["codigo"] == "METODO_AMBIGUO" for a in result["alertas"]))

    def test_standard_library_call_does_not_mark_homonyms(self):
        blood = '''@export("walden_run_v2") pub fn run() { std.num.min(2, 3) }
        priv fn First.min(x: First) {}
        priv fn Second.min(x: Second) {}
        '''
        self.assertEqual(alerts(qa.verificar(project(blood))),
                         {("SEM_CHAMADA", "First.min"), ("SEM_CHAMADA", "Second.min")})

    def test_ambiguity_only_in_tests_preserves_confirmed_production(self):
        blood = '''@export("walden_run_v2") pub fn run(x: A) { x.paint() }
            priv fn A.paint(a: A) {}
            priv fn B.paint(b: B) { b.finish() }
            priv fn B.finish(b: B) {}
            test "unknown" { let p = dynamic() p.paint() }
        '''
        result = qa.verificar(project(blood))
        self.assertEqual(alerts(result), {("METODO_AMBIGUO", "p.paint")})
        self.assertEqual(result["funcoes"]["A.paint"]["uso"], "producao")
        for name in ("B.paint", "B.finish"):
            self.assertEqual(result["funcoes"][name]["uso"], "incerto")

    def test_exported_method_preserves_exact_symbol_and_abi_diagnostics(self):
        blood = '''@export("walden_run_v2") pub fn Pen.start(p: Pen) { p.emit() }
            priv fn Pen.emit(p: Pen) {}
        '''
        result = qa.verificar(project(blood), IMPORTS, EXPORTS)
        self.assertEqual(alerts(result), set())
        self.assertEqual(result["simbolos"]["walden_run_v2"]["funcao"], "Pen.start")
        self.assertEqual(result["funcoes"]["Pen.emit"]["caminho"], ["Pen.start", "Pen.emit"])
        old = IMPORTS.replace("walden_run_v2", "walden_old")
        self.assertEqual(alerts(qa.verificar(project(blood), old, EXPORTS)),
                         alerts(qa.verificar(project(), old, EXPORTS)))


class Abi(unittest.TestCase):
    def test_import_scope_and_independent_optional_dumps(self):
        for imports, exports in ((IMPORTS, None), (None, EXPORTS), (IMPORTS, EXPORTS)):
            with self.subTest(imports=bool(imports), exports=bool(exports)):
                result = qa.verificar(project(), imports, exports)
                self.assertEqual(alerts(result), set())
                self.assertEqual(result["imports"], ["walden_run_v2"] if imports else None)
                self.assertEqual(result["exports"], ["walden_run_v2"] if exports else None)

    def test_exact_name_including_decoration_and_forwarder(self):
        imports = IMPORTS.replace("A walden_run_v2", "A walden_old")
        exports = EXPORTS.replace("walden_run_v2", "_walden_run_v2@8")
        exports = exports.replace("  Summary", "   3  2 walden_next = lib.walden_old\n  Summary")
        result = qa.verificar(project(), imports, exports)
        self.assertEqual(result["exports"], ["_walden_run_v2@8", "walden_next"])
        for item in [("IMPORT_SEM_DLL", "walden_old"), ("IMPORT_SEM_EXPORT", "walden_old"),
                     ("RUST_SEM_IMPORT", "walden_run_v2"), ("DLL_AUSENTE", "walden_run_v2"),
                     ("DLL_EXTRA", "_walden_run_v2@8")]:
            self.assertIn(item, alerts(result))

    def test_no_silent_success_for_wrong_dump_or_empty_project(self):
        for args in [(project(), "", None), (project(), EXPORTS, None),
                     (project(), None, IMPORTS), (project(), None, "nonsense"), ({},),
                     ({"core/only_test.blood": BLOOD, "src/ui.rs": RUST},)]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                qa.verificar(*args)

    def test_truncated_or_inconsistent_dumps_fail_before_comparison(self):
        for imports, exports in [("walden_core.dll\n", None),
                                 (None, "ordinal hint RVA name\n"),
                                 ("walden_core.dll\n broken walden_run_v2\n", None),
                                 (None, "ordinal hint RVA name\n broken walden_run_v2\n")]:
            with self.subTest(imports=imports, exports=exports), self.assertRaises(ValueError):
                qa.verificar(project(), imports, exports)

    def test_binary_import_does_not_prove_source_call(self):
        result = qa.verificar(project(rust="fn main() {}"), IMPORTS, EXPORTS)
        self.assertIn(("IMPORT_SEM_RUST", "walden_run_v2"), alerts(result))
        self.assertEqual(result["funcoes"]["run"]["uso"], "incerto")

    def test_exported_but_not_imported_test_abi_is_not_a_missing_import(self):
        blood = BLOOD.replace("priv fn middle", '@export("walden_middle") pub fn middle')
        rust = RUST + "\n#[cfg(test)] pub fn test() { ffi::walden_middle() }"
        exports = EXPORTS.replace("  Summary", "   3  2 00003000 walden_middle\n  Summary")
        result = qa.verificar(project(blood, rust), IMPORTS, exports)
        self.assertEqual(alerts(result), {("ABI_SO_TESTE", "walden_middle")})

    def test_text_decoding(self):
        for enc in ("utf-8-sig", "utf-16", "cp1252"):
            with self.subTest(enc=enc):
                data = "Seção\n" + EXPORTS
                self.assertEqual(qa.decode_dump(data.encode(enc)), data)
        with self.assertRaises(ValueError):
            qa.decode_dump(b"MZ\x00\x00\xff")

    def test_actual_cli_options_with_synthetic_dumps(self):
        reports = {"exe.txt": IMPORTS.encode("utf-16"), "dll.txt": EXPORTS.encode("utf-8-sig")}
        out = io.StringIO()
        with patch.object(qa, "read_sources", return_value=project()) as read:
            with patch.object(qa, "checked", side_effect=lambda p: p), redirect_stdout(out):
                with patch.object(qa.Path, "read_bytes", lambda p: reports[p.name]):
                    self.assertEqual(qa.main(["--root", "synthetic", "--imports", "exe.txt",
                                              "--exports", "dll.txt", "--json"]), 0)
        read.assert_called_once_with(qa.Path("synthetic"))
        self.assertEqual(json.loads(out.getvalue()), qa.verificar(project(), IMPORTS, EXPORTS))

    def test_correct_symbol_in_wrong_dll_is_not_an_import(self):
        imports = IMPORTS.replace("WALDEN_CORE.DLL", "unrelated.dll")
        result = qa.verificar(project(), imports, EXPORTS)
        self.assertEqual(result["imports"], [])
        self.assertEqual(alerts(result), {("RUST_SEM_IMPORT", "walden_run_v2")})

    def test_delay_load_sections_and_dump_addresses(self):
        imports = IMPORTS + """
            Section contains the following delay load imports:
            walden_core.dll
                0000000000123456     A walden_run_v2
                0000000000123457     F walden_old
            Summary
                01 walden_extra
        """
        result = qa.verificar(project(), imports)
        self.assertEqual(result["imports"], ["walden_old", "walden_run_v2"])

    def test_cli_json_exit_codes_and_no_real_files(self):
        out = io.StringIO()
        with patch.object(qa, "read_sources", return_value=project()), redirect_stdout(out):
            self.assertEqual(qa.main(["--json"]), 0)
        self.assertEqual(json.loads(out.getvalue()), qa.verificar(project()))
        with patch.object(qa, "read_sources", return_value=project(rust="fn main() {}")):
            with redirect_stdout(io.StringIO()):
                self.assertEqual(qa.main([]), 1)
        with patch.object(qa, "read_sources", side_effect=OSError("synthetic")):
            with redirect_stderr(io.StringIO()):
                self.assertEqual(qa.main([]), 2)


if __name__ == "__main__":
    unittest.main()
