#!/usr/bin/env python3
"""Prepare a JetBrains update repository from the actual release archives."""

import argparse
import hashlib
import io
import json
import re
import shutil
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from urllib.parse import urlsplit

PLUGIN_ID = "com.birkankader.claude-code-for-acme"
BASE_URL = "https://birkankader.com/plugins/acme"


def version_key(version):
    if not re.fullmatch(r"\d+\.\d+(?:\.\d+){0,2}", version):
        raise ValueError("Use a numeric release version, for example 0.3 or 0.3.1.")
    parts = tuple(int(part) for part in version.split("."))
    return parts + (0,) * (4 - len(parts))


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def descriptor(plugin_zip):
    with zipfile.ZipFile(plugin_zip) as archive:
        if archive.testzip():
            raise ValueError("Plugin ZIP failed its integrity check.")
        matches = []
        for name in archive.namelist():
            if not re.fullmatch(r"[^/]+/lib/[^/]+\.jar", name):
                continue
            with zipfile.ZipFile(io.BytesIO(archive.read(name))) as jar:
                if "META-INF/plugin.xml" in jar.namelist():
                    matches.append(ET.fromstring(jar.read("META-INF/plugin.xml")))
    if len(matches) != 1 or matches[0].findtext("id") != PLUGIN_ID:
        raise ValueError("Expected exactly one Acme plugin descriptor in the ZIP.")
    result = matches[0]
    version_key(result.findtext("version", ""))
    compatibility = result.find("idea-version")
    if compatibility is None or not compatibility.get("since-build"):
        raise ValueError("Plugin descriptor has no since-build compatibility bound.")
    return result


def prepare(plugin_zip, source_zip, output, base_url=BASE_URL):
    parsed = urlsplit(base_url)
    if (parsed.scheme != "https" or not parsed.netloc or parsed.query
            or parsed.fragment or parsed.username or parsed.password):
        raise ValueError("Repository URL must be HTTPS, without credentials, query or fragment.")
    base_url = base_url.rstrip("/")
    plugin = descriptor(plugin_zip)
    version = plugin.findtext("version")
    with zipfile.ZipFile(source_zip) as source:
        if source.testzip():
            raise ValueError("Source ZIP failed its integrity check.")
        properties = source.read("ai-bridge-source/gradle.properties").decode()
        match = re.search(r"^pluginVersion=(.+)$", properties, re.M)
        if not match or match.group(1).strip() != version:
            raise ValueError("Source archive version does not match the plugin ZIP.")

    plugin_hash, source_hash = sha256(plugin_zip), sha256(source_zip)
    plugin_name = f"claude-code-for-acme-{version}-{plugin_hash[:12]}.zip"
    source_name = f"claude-code-for-acme-{version}-source-{source_hash[:12]}.zip"
    feed_path = output / "updatePlugins.xml"
    if feed_path.exists():
        previous = ET.parse(feed_path).getroot().find("plugin")
        if previous is None or previous.get("id") != PLUGIN_ID:
            raise ValueError("Existing update feed does not belong to Acme.")
        old_key, new_key = version_key(previous.get("version", "")), version_key(version)
        if new_key < old_key:
            raise ValueError("Refusing to replace the feed with an older version.")
        if new_key == old_key:
            metadata = json.loads((output / "release.json").read_text())
            if (metadata["pluginSha256"] != plugin_hash
                    or metadata["sourceSha256"] != source_hash
                    or previous.get("version") != version):
                raise ValueError("This version is already published with different files. Increase pluginVersion.")

    feed = ET.Element("plugins")
    entry = ET.SubElement(feed, "plugin", id=PLUGIN_ID, version=version,
                          url=f"{base_url}/{plugin_name}")
    compatibility = plugin.find("idea-version")
    ET.SubElement(entry, "idea-version", compatibility.attrib)
    ET.SubElement(entry, "name").text = plugin.findtext("name", "AI Bridge")
    ET.SubElement(entry, "description").text = (
        (plugin.findtext("description") or "")
        + f'<p>Corresponding source: <a href="{base_url}/{source_name}">Source ZIP</a></p>'
    )
    if plugin.findtext("change-notes"):
        ET.SubElement(entry, "change-notes").text = plugin.findtext("change-notes")
    for dependency in plugin.findall("depends"):
        if dependency.get("optional") != "true":
            ET.SubElement(entry, "depends").text = dependency.text
    ET.indent(feed)
    metadata = {
        "pluginId": PLUGIN_ID, "version": version,
        "pluginFile": plugin_name, "pluginSha256": plugin_hash,
        "sourceFile": source_name, "sourceSha256": source_hash,
        "repositoryUrl": f"{base_url}/updatePlugins.xml",
        "ideaVersion": compatibility.attrib,
    }
    output.mkdir(parents=True, exist_ok=True)
    # Publish complete archives before changing the feed. Keep earlier archives
    # available for IDEs which have already downloaded the previous feed.
    with tempfile.TemporaryDirectory(prefix=".acme-release-", dir=output.parent) as temp:
        stage = Path(temp)
        shutil.copyfile(plugin_zip, stage / plugin_name)
        shutil.copyfile(source_zip, stage / source_name)
        (stage / "release.json").write_text(json.dumps(metadata, indent=2) + "\n")
        (stage / "SHA256SUMS.txt").write_text(
            f"{plugin_hash}  {plugin_name}\n{source_hash}  {source_name}\n"
        )
        ET.ElementTree(feed).write(stage / "updatePlugins.xml", encoding="utf-8", xml_declaration=True)
        for name in [plugin_name, source_name, "SHA256SUMS.txt", "release.json", "updatePlugins.xml"]:
            (stage / name).replace(output / name)
    return metadata


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plugin", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--base-url", default=BASE_URL)
    args = parser.parse_args()
    try:
        result = prepare(args.plugin, args.source, args.output, args.base_url)
    except (ValueError, KeyError, OSError, zipfile.BadZipFile, ET.ParseError) as error:
        parser.exit(1, f"Cannot prepare plugin repository: {error}\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
