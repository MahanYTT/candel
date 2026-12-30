#!/usr/bin/env python3
"""Check and optionally launch a *locally built, trusted* private candidate after relocation.

An archive digest must be supplied separately (the staging receipt). Neither a
manifest inside an arbitrary ZIP nor these unsigned checks authenticates a publisher.
All execution is hidden, isolated from the owner's Candel profile, and loopback only.
"""
import argparse
import hashlib
import json
import re
import shutil
import stat
import tempfile
import zipfile
from pathlib import Path

from stage_windows_candidate import clean, is_x64_unsigned, output, require, run, sha, verify_cli, verify_daemon

LEGAL = {
    "LICENSE": "LICENSE",
    "NOTICE": "NOTICE",
    "GPUI-LICENSE-APACHE": "apps/candel-desktop/GPUI-LICENSE-APACHE",
    "Inter-OFL.txt": "packaging/notices/Inter-OFL.txt",
    "JetBrainsMono-OFL.txt": "packaging/notices/JetBrainsMono-OFL.txt",
}
EXES = {"Candel-Desktop.exe", "candel.exe", "candel-daemon.exe"}
MEMBERS = set(LEGAL) | EXES | {"START-HERE.txt", "candidate.json", "SHA256SUMS.txt"}
LIMIT = 256 << 20


def parse_sums(data):
    sums = {}
    for line in data.splitlines():
        match = re.fullmatch(r"([a-f0-9]{64})  ([^/\\\r\n]+)", line)
        require(match is not None, "malformed package checksum line")
        digest, name = match.groups()
        require(name not in sums, "duplicated package checksum")
        sums[name] = digest
    require(set(sums) == MEMBERS - {"SHA256SUMS.txt"}, "incomplete checksum list")
    return sums


def unpack(archive, expected_sha, dest):
    require(re.fullmatch(r"[a-f0-9]{64}", expected_sha) and sha(archive) == expected_sha,
            "archive did not match the independently supplied SHA-256")
    require(dest.is_dir() and not any(dest.iterdir()), "fresh empty extraction directory required")
    with zipfile.ZipFile(archive) as z:
        infos = z.infolist()
        require(len(infos) == len(MEMBERS) and {i.filename for i in infos} == MEMBERS,
                "unexpected, missing or duplicate archive members")
        for info in infos:
            mode = (info.external_attr >> 16) & 0xFFFF
            require(not info.is_dir() and stat.S_IFMT(mode) in {0, stat.S_IFREG}
                    and 0 < info.file_size < (LIMIT if info.filename in EXES else (1 << 20)),
                    "non-regular, oversized or empty package member")
        sums = parse_sums(z.read("SHA256SUMS.txt").decode("ascii"))
        for info in infos:
            item = dest / info.filename
            with z.open(info) as src, item.open("xb") as dst:
                shutil.copyfileobj(src, dst, 1 << 20)
            require(item.stat().st_size == info.file_size, "incomplete archive extraction")
            if info.filename in sums:
                require(sha(item) == sums[info.filename], "extracted checksum mismatch: "+item.name)
    return sums


def embedded(client, base, src):
    site = src / "apps/candel-site"
    files = {"/": site/"index.html", "/app/": site/"app/index.html",
             "/mobile/": site/"mobile/index.html", "/docs/": site/"docs/index.html",
             "/NOTICE":src/"NOTICE", "/LICENSE":src/"LICENSE"}
    for sub in ("market.css", "og-card.svg", "favicon.svg", "app/sw.js", "mobile/sw.js",
                "mobile/manifest.webmanifest", "open-data/twse-observations.json"):
        files["/"+sub] = site/sub
    tracked = output(["git","ls-files","--","apps/candel-site/js/"],src).splitlines()
    require(bool(tracked), "missing tracked browser sources")
    extras = output(["git","ls-files","--","apps/candel-site/open-data/",
                     "apps/candel-site/reports/","apps/candel-site/app/",
                     "apps/candel-site/mobile/"],src).splitlines()
    for path in [*tracked,*extras]:
        p = src/path
        if p.suffix.lower() not in {".js",".mjs",".json",".html",".css",".svg"}:
            continue  # Keep source-only documentation out of the list of expected HTTP routes.
        route = "/"+p.relative_to(site).as_posix()
        if route.endswith("/index.html"):route=route[:-len("index.html")]
        files[route]=p
    for route, path in sorted(files.items()):
        expected = path.read_bytes()
        with client.open(base+route, timeout=5) as response:
            wire = response.read(len(expected)+1024)
            require(response.status == 200 and response.geturl() == base+route, "wrong local route: "+route)
            content_type = response.headers.get_content_type()
            if path.suffix == ".html":
                require(content_type == "text/html", "not a page: "+route)
                expected = expected.replace(b'data-candel-target="static"', b'data-candel-target="node"')
                expected = expected.replace(b'data-candel-spot="restricted"', b'data-candel-spot="local"')
            elif path.suffix in (".mjs", ".js"):
                require(content_type in {"application/javascript","text/javascript"}, "wrong JS MIME: "+route)
            elif path.suffix == ".json":
                require(content_type == "application/json", "wrong bundled data MIME: "+route)
            elif path.suffix == ".css":
                require(content_type == "text/css", "wrong CSS MIME: "+route)
            require(wire == expected, "embedded bytes differ from this checkout: "+route)
    data = json.loads(files["/open-data/twse-observations.json"].read_bytes())
    require(data["source"] == "twse_open_data" and data["dataset_url"] == "https://data.gov.tw/en/datasets/11549"
            and data["license_url"] == "https://data.gov.tw/en/license", "missing source attribution")
    require(data["listings"] and all(row.get("currency") == "TWD" and row.get("mic_code") == "XTAI"
            and row.get("sessions") for row in data["listings"]), "missing observed archive identities")
    return {"source_matched_routes": sorted(files), "reference": data["dataset_url"],
            "bundled_symbols": sorted(row["symbol"] for row in data["listings"]),
            "live_upstream": False}


def qualify(archive, expected_sha, workspace, expected_commit, evidence):
    import os
    require(os.name == "nt", "an actual Windows host is required for Clean Room runtime checks")
    root = workspace.resolve(strict=True)
    require(re.fullmatch("[a-f0-9]{40}", expected_commit), "exact committed source revision required")
    clean(root, expected_commit)
    tree = output(["git","rev-parse","HEAD^{tree}"], root)
    evidence.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="relocated candidate ",dir=evidence) as temp:
        t = Path(temp)
        app = t / "Candel extracted"; app.mkdir()
        sums = unpack(archive, expected_sha, app)
        manifest = json.loads((app/"candidate.json").read_bytes())
        require(manifest["source_commit"] == expected_commit and manifest["source_tree"] == tree,
                "archive manifest identifies a different revision or tree")
        require(manifest["platform"] == "Windows x86_64" and manifest["profile"] == "release"
                and set(manifest["executables"]) == EXES, "not a three-binary Windows release-profile candidate")
        for name,path in LEGAL.items():
            require((app/name).read_bytes() == (root/path).read_bytes(), "source notice differs: "+name)
        guide = (app/"START-HERE.txt").read_text(encoding="utf-8")
        require(all(s in guide for s in (expected_commit,"Candel-Desktop.exe","127.0.0.1:8787/app/",
                                         "127.0.0.1:8787/mobile/","CANDEL_DATA_DIR","VCRUNTIME140.dll","latest-supported-vc-redist","unsigned")), "incomplete start instructions")
        for name in sorted(EXES):
            exe = app/name; rec = manifest["executables"][name]
            require(rec["sha256"] == sums[name] and rec["bytes"] == exe.stat().st_size
                    and rec["cargo_profile"]["test"] is False and rec["cargo_profile"]["debug_assertions"] is False
                    and not set(rec["features"]) & {"native-qa","legacy-server","simulation-lab"}
                    and rec["authenticode"] == "unsigned" and is_x64_unsigned(exe),
                    "wrong shipping features, digest, PE or manifest for "+name)
        home = t/"new profile"; home.mkdir()
        cli = verify_cli(app/"candel.exe",home,manifest["version"])
        daemon = verify_daemon(app/"candel-daemon.exe",home,manifest["version"],
                               check_web=lambda client,base: embedded(client,base,root))
        shell = shutil.which("pwsh") or shutil.which("powershell")
        require(shell, "PowerShell required for the native first-draw gate")
        # No script is put in the archive and no copy of an earlier executable is used.
        with (evidence/"hidden-native-launch.log").open("xb") as log:
            run([shell,"-NoLogo","-NoProfile","-File",root/"scripts/check-native.ps1",
                 "-Executable",app/"Candel-Desktop.exe","-EvidenceDir",evidence/"native-first-draw"],
                t,stdout=log,stderr=-2)
        require(all(sha(app/name)==value for name,value in sums.items()), "a runtime changed packaged bytes")
        clean(root,expected_commit)
        result={"source_commit":expected_commit,"source_tree":tree,"archive_sha256":expected_sha,
                "unsigned_private_candidate":True,"fresh_relocated_profile":True,"verified_members":sorted(MEMBERS),
                "cli":cli,"daemon":daemon,"native":"extracted production GPUI first draw; hidden, same Windows host"}
    (evidence/"result.json").write_text(json.dumps(result, indent=2)+"\n",encoding="utf-8")
    return result


if __name__ == "__main__":
    arg=argparse.ArgumentParser(description=__doc__)
    for name in ("archive","workspace","evidence-dir"):
        arg.add_argument("--"+name, type=Path, required=True)
    arg.add_argument("--expected-sha256",required=True)
    arg.add_argument("--expected-commit",required=True)
    a=arg.parse_args()
    result=qualify(a.archive,a.expected_sha256,a.workspace,a.expected_commit,a.evidence_dir)
    print("Verified archive", result["archive_sha256"],"from",result["source_commit"],
          "| embedded routes:",len(result["daemon"]["embedded_web"]["source_matched_routes"]))
