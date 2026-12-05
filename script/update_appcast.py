#!/usr/bin/env python3
"""Adds one release to the Sparkle appcast and keeps the older items.

usage: script/update_appcast.py --output FILE [--existing FILE] --version V
         --build-number N --archive ZIP --url URL --notes-url URL --sign-output TEXT
         [--minimum-system-version 15.0] [--pub-date RFC2822]

--build-number is CFBundleVersion of that build (the workflow run number).
Sparkle compares it with the app's CFBundleVersion, so it must rise with each
release. It becomes <sparkle:version>; the SemVer string becomes
<sparkle:shortVersionString>.
--sign-output is the line that Sparkle's `sign_update` prints:
    sparkle:edSignature="..." length="..."
The script checks that `length` matches the archive. A version with a
pre-release part (0.1.31-beta) gets <sparkle:channel>beta</sparkle:channel>,
so only builds that opted into the beta channel see it. An item with the same
SemVer version is replaced, so a release built again does not make a duplicate.
The newest item goes first. It reads and writes no secret.
"""

import argparse
import email.utils
import os
import re
import sys
import xml.etree.ElementTree as ET

SPARKLE_NS = "http://www.andymatuschak.org/xml-namespaces/sparkle"
DC_NS = "http://purl.org/dc/elements/1.1/"
ET.register_namespace("sparkle", SPARKLE_NS)
ET.register_namespace("dc", DC_NS)

VERSION_PATTERN = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.]+)?$")


def sparkle(tag):
    return "{%s}%s" % (SPARKLE_NS, tag)


def parse_sign_output(text):
    signature = re.search(r'sparkle:edSignature="([A-Za-z0-9+/]+=*)"', text)
    length = re.search(r'length="([0-9]+)"', text)
    if not signature or not length:
        raise SystemExit("sign_update output has no edSignature and length.")
    return signature.group(1), int(length.group(1))


def new_feed():
    rss = ET.Element("rss", {"version": "2.0"})
    channel = ET.SubElement(rss, "channel")
    ET.SubElement(channel, "title").text = "Rafu"
    ET.SubElement(channel, "description").text = "Rafu update feed"
    ET.SubElement(channel, "language").text = "en"
    return ET.ElementTree(rss)


def load_feed(path):
    if path and os.path.isfile(path) and os.path.getsize(path) > 0:
        tree = ET.parse(path)
        root = tree.getroot()
        if root.tag != "rss" or root.find("channel") is None:
            raise SystemExit("The existing appcast is not an RSS feed with a channel.")
        return tree
    return new_feed()


def build_item(args, signature, length):
    item = ET.Element("item")
    ET.SubElement(item, "title").text = "Rafu %s" % args.version
    ET.SubElement(item, "pubDate").text = args.pub_date or email.utils.formatdate(usegmt=True)
    ET.SubElement(item, sparkle("version")).text = args.build_number
    ET.SubElement(item, sparkle("shortVersionString")).text = args.version
    ET.SubElement(item, sparkle("minimumSystemVersion")).text = args.minimum_system_version
    if "-" in args.version:
        ET.SubElement(item, sparkle("channel")).text = "beta"
    ET.SubElement(item, sparkle("releaseNotesLink")).text = args.notes_url
    ET.SubElement(
        item,
        "enclosure",
        {
            "url": args.url,
            "length": str(length),
            "type": "application/octet-stream",
            sparkle("edSignature"): signature,
        },
    )
    return item


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True)
    parser.add_argument("--existing")
    parser.add_argument("--version", required=True)
    parser.add_argument("--build-number", required=True)
    parser.add_argument("--archive", required=True)
    parser.add_argument("--url", required=True)
    parser.add_argument("--notes-url", required=True)
    parser.add_argument("--sign-output", required=True)
    parser.add_argument("--minimum-system-version", default="15.0")
    parser.add_argument("--pub-date")
    args = parser.parse_args()

    if not VERSION_PATTERN.match(args.version):
        raise SystemExit("Version '%s' is not a semantic version." % args.version)
    if not re.match(r"^[0-9]+$", args.build_number):
        raise SystemExit("The build number must be a whole number.")
    if not args.url.startswith("https://"):
        raise SystemExit("The archive URL must use https.")
    signature, length = parse_sign_output(args.sign_output)
    archive_size = os.path.getsize(args.archive)
    if length != archive_size:
        raise SystemExit(
            "sign_update length %d differs from the archive size %d." % (length, archive_size)
        )

    tree = load_feed(args.existing)
    channel = tree.getroot().find("channel")
    for old in list(channel.findall("item")):
        if old.findtext(sparkle("shortVersionString")) == args.version:
            channel.remove(old)
    items = channel.findall("item")
    position = list(channel).index(items[0]) if items else len(list(channel))
    channel.insert(position, build_item(args, signature, length))

    ET.indent(tree, space="  ")
    tree.write(args.output, encoding="utf-8", xml_declaration=True)
    with open(args.output, "a", encoding="utf-8") as handle:
        handle.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
