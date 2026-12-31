"""Run the page inspection script against synthetic documents. No browser."""
from pathlib import Path
import json
import re
import shutil
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
MEDIA = ROOT / "src" / "media.rs"


def rust_script(source, marker):
    start = source.index(marker)
    raw = source.index('r#"', start)
    end = source.index('"#', raw + 3)
    return source[raw + 3 : end].replace("{{", "{").replace("}}", "}")


def inspect_script():
    source = MEDIA.read_text(encoding="utf-8")
    position = rust_script(source, "pub fn position(")
    target = "document.querySelector('video[data-walden-pip]') || list.find(v=>!v.paused) || list[0]"
    position = position.replace("{target}", target)
    inspect = rust_script(source, "pub fn inspect(")
    return inspect.replace("{}", position, 1)


HARNESS = r"""
const spec = JSON.parse(process.argv[1]);
const nodes = spec.nodes.map((node) => ({
  localName: node.localName,
  shadowRoot: node.shadowRoot || null,
  type: node.type,
  value: node.value,
  defaultValue: node.defaultValue,
  checked: node.checked,
  defaultChecked: node.defaultChecked,
  files: node.files,
  options: node.options,
  paused: node.paused,
  ended: node.ended,
  srcObject: node.srcObject || null,
  currentSrc: node.currentSrc || "",
  currentTime: node.currentTime || 0,
  attrs: node.attrs || {},
  getAttribute(name) { return Object.prototype.hasOwnProperty.call(this.attrs, name) ? this.attrs[name] : null; },
}));
function matches(node, selector) {
  if (selector === "*") return true;
  return selector.split(",").some((part) => {
    const item = part.trim();
    if (item === node.localName) return true;
    if (item === "[contenteditable]") return Object.prototype.hasOwnProperty.call(node.attrs, "contenteditable");
    if (item === "audio,video") return node.localName === "audio" || node.localName === "video";
    if (item === "iframe,frame,object,embed") return ["iframe", "frame", "object", "embed"].includes(node.localName);
    return false;
  });
}
global.window = { scrollY: 0 };
global.document = {
  designMode: spec.designMode || "off",
  querySelectorAll(selector) {
    if (selector === "audio,video") return nodes.filter((node) => node.localName === "audio" || node.localName === "video");
    return nodes.filter((node) => matches(node, selector));
  },
  querySelector(selector) {
    if (selector === "video[data-walden-pip]") return null;
    const found = nodes.filter((node) => matches(node, selector));
    return found[0] || null;
  },
};
const report = eval(process.argv[2]);
process.stdout.write(JSON.stringify(report));
"""


@unittest.skipUnless(shutil.which("node"), "node is required to run the page script")
class FormInspectionTests(unittest.TestCase):
    def report(self, **spec):
        script = inspect_script()
        result = subprocess.run(
            ["node", "-e", HARNESS, json.dumps(spec), script],
            check=True,
            capture_output=True,
            text=True,
        )
        return json.loads(result.stdout)

    def test_unchanged_field_is_clean_and_edited_field_is_changed(self):
        clean = self.report(
            nodes=[{"localName": "input", "type": "text", "value": "inicio", "defaultValue": "inicio"}]
        )
        changed = self.report(
            nodes=[{"localName": "textarea", "value": "rascunho", "defaultValue": ""}]
        )
        self.assertEqual(clean[-1], 16)
        self.assertEqual(changed[-1], 17)
        self.assertNotIn("rascunho", json.dumps(changed))

    def test_checkbox_select_and_file_compare_without_exporting_contents(self):
        checked = self.report(
            nodes=[{
                "localName": "input",
                "type": "checkbox",
                "checked": True,
                "defaultChecked": False,
                "value": "segredo",
                "defaultValue": "segredo",
            }]
        )
        selected = self.report(
            nodes=[{
                "localName": "select",
                "options": [{"selected": True, "defaultSelected": False}],
            }]
        )
        uploaded = self.report(
            nodes=[{"localName": "input", "type": "file", "files": [{"name": "privado.txt"}]}]
        )
        self.assertEqual(checked[-1], 17)
        self.assertEqual(selected[-1], 17)
        self.assertEqual(uploaded[-1], 17)
        packed = json.dumps([checked, selected, uploaded])
        self.assertNotIn("segredo", packed)
        self.assertNotIn("privado.txt", packed)

    def test_contenteditable_and_shadow_fail_closed(self):
        unknown = self.report(
            nodes=[{"localName": "div", "attrs": {"contenteditable": "true"}}]
        )
        shadow = self.report(nodes=[{"localName": "div", "shadowRoot": {}}])
        design = self.report(nodes=[], designMode="on")
        self.assertEqual(unknown[-1], 18)
        self.assertEqual(shadow[-1], 8)
        self.assertEqual(design[-1], 18)

    def test_script_source_does_not_return_field_text(self):
        source = MEDIA.read_text(encoding="utf-8")
        self.assertIn("el.value !== el.defaultValue", source)
        self.assertNotIn("return el.value", source)
        self.assertIsNone(re.search(r"querySelector\(\s*'input:", source))


if __name__ == "__main__":
    unittest.main()
