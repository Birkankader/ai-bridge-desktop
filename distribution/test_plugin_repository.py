import io
import json
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

from plugin_repository import PLUGIN_ID, prepare


class RepositoryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.output = self.root / "site" / "public" / "plugins" / "ai-bridge"
        self.plugin, self.source = self.archives("0.9")

    def archives(self, version, plugin_id=PLUGIN_ID, source_version=None, payload="first"):
        descriptor = f"""<idea-plugin><id>{plugin_id}</id><version>{version}</version>
        <name>AI Bridge</name><idea-version since-build="242"/>
        <description>AI Bridge &amp; tools</description><change-notes>Changes</change-notes>
        <depends>com.intellij.modules.platform</depends>
        <depends optional="true">com.intellij.modules.jcef</depends></idea-plugin>"""
        jar_bytes = io.BytesIO()
        with zipfile.ZipFile(jar_bytes, "w") as jar:
            jar.writestr("META-INF/plugin.xml", descriptor)
            jar.writestr("payload", payload)
        plugin = self.root / f"plugin-{version}.zip"
        with zipfile.ZipFile(plugin, "w") as archive:
            archive.writestr("ai-bridge/lib/aibridge.jar", jar_bytes.getvalue())
        source = self.root / f"source-{version}.zip"
        with zipfile.ZipFile(source, "w") as archive:
            archive.writestr("ai-bridge-source/gradle.properties",
                             f"pluginVersion={source_version or version}\n")
        return plugin, source

    def test_feed_matches_embedded_descriptor_and_archive_hashes(self):
        result = prepare(self.plugin, self.source, self.output)
        entry = ET.parse(self.output / "updatePlugins.xml").getroot().find("plugin")
        self.assertEqual(entry.get("id"), PLUGIN_ID)
        self.assertEqual(entry.get("version"), "0.9")
        self.assertEqual(entry.find("idea-version").attrib, {"since-build": "242"})
        self.assertEqual([dep.text for dep in entry.findall("depends")], ["com.intellij.modules.platform"])
        self.assertIn(result["sourceFile"], entry.findtext("description"))
        self.assertEqual((self.output / result["pluginFile"]).read_bytes(), self.plugin.read_bytes())
        self.assertEqual(json.loads((self.output / "release.json").read_text()), result)

    def test_preparation_is_idempotent(self):
        result = prepare(self.plugin, self.source, self.output)
        self.assertEqual(prepare(self.plugin, self.source, self.output), result)

    def test_changed_same_version_keeps_previous_feed_and_files(self):
        prepare(self.plugin, self.source, self.output)
        before = {p.name: p.read_bytes() for p in self.output.iterdir()}
        plugin, source = self.archives("0.9", payload="different")
        with self.assertRaisesRegex(ValueError, "Increase pluginVersion"):
            prepare(plugin, source, self.output)
        self.assertEqual({p.name: p.read_bytes() for p in self.output.iterdir()}, before)

    def test_numeric_upgrade_preserves_older_downloads(self):
        previous = prepare(self.plugin, self.source, self.output)
        plugin, source = self.archives("0.10")
        prepare(plugin, source, self.output)
        self.assertTrue((self.output / previous["pluginFile"]).exists())
        self.assertTrue((self.output / previous["sourceFile"]).exists())
        with self.assertRaisesRegex(ValueError, "older version"):
            prepare(self.plugin, self.source, self.output)

    def test_wrong_plugin_is_rejected_before_writing(self):
        plugin, source = self.archives("1.0", plugin_id="other.plugin")
        with self.assertRaisesRegex(ValueError, "AI Bridge plugin descriptor"):
            prepare(plugin, source, self.output)
        self.assertFalse(self.output.exists())

    def test_mismatched_source_version_is_rejected(self):
        plugin, source = self.archives("1.0", source_version="0.9")
        with self.assertRaisesRegex(ValueError, "Source archive version"):
            prepare(plugin, source, self.output)
        self.assertFalse(self.output.exists())

    def test_insecure_or_credential_url_is_rejected(self):
        for url in ["http://example.com", "https://user:secret@example.com", "https://example.com?a=b"]:
            with self.subTest(url=url), self.assertRaisesRegex(ValueError, "Repository URL"):
                prepare(self.plugin, self.source, self.output, url)

    def test_unrelated_site_files_are_preserved(self):
        homepage = self.output.parents[1] / "index.html"
        homepage.parent.mkdir(parents=True)
        homepage.write_text("existing site")
        prepare(self.plugin, self.source, self.output)
        self.assertEqual(homepage.read_text(), "existing site")


if __name__ == "__main__":
    unittest.main()
