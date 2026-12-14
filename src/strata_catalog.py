"""Bridge to the installed Strata Terminal. Only its own pinned files can be queued."""
import json
import shutil
import sys
from pathlib import Path

terminal = Path(sys.argv[1])
sys.path.insert(0, str(terminal))
from strata_control import download_service as queue

base = terminal.parents[2] / "Strata-data"


def packages(catalog):
    from strata_control.download_files import urls_for
    from strata_control.model_scan import build_sets
    setup = catalog.strata.setup_module()
    for build in build_sets(setup):
        key = build["family"], build["model"]
        folder = catalog.model_folder(base, *key)
        if not folder.resolve().is_relative_to(base.resolve()):
            continue
        files = []
        for slot in build["slots"]:
            if slot.get("built") or (slot["optional"] and slot["role"] not in ("vision", "mmproj", "mtp")):
                continue
            pin = slot["pins"][0]
            name = pin["name"]
            dest = folder / name
            if (not pin["size"] or not pin["sha"] or len(pin["sha"]) != 64
                    or dest.name != name or dest.resolve().parent != folder.resolve()
                    or not urls_for(setup, build, pin)):
                if slot["optional"]:
                    continue
                break
            files.append(dict(name=name, to=str(dest), bytes=pin["size"], sha256=pin["sha"],
                              role=pin["role"], optional=slot["optional"]))
        else:
            if any(not f["optional"] for f in files):
                yield key, files


def hf(action, *args):
    import hashlib
    import re
    import time
    from urllib.parse import quote, urlencode
    from urllib.request import urlopen
    from strata_control.model_scan import build_sets
    hub = "https://huggingface.co/"

    def metadata(path):
        with urlopen(hub + "api/models" + path, timeout=20) as response:
            return json.loads(response.read(16 << 20))

    if action == "search":
        order = args[1] if len(args)>1 else "downloads"
        if order not in ("downloads", "likes", "lastModified", "trendingScore"):
            raise ValueError("Invalid sort")
        terms = args[0].strip().removeprefix("https://huggingface.co/").split("/tree/")[0].strip("/").split()
        fields = ["gguf", "siblings", "likes", "tags", "downloads", "lastModified",
                  "pipeline_tag", "gated", "private"]
        params = dict(filter="gguf", sort=order, direction=-1, limit=80, expand=fields)
        if terms:
            params["search"] = terms[0]
        if terms and "/" in terms[0]:
            params["search"] = terms[0].split("/", 1)[1]
            params["author"] = terms[0].split("/", 1)[0]
        catalog = {p["name"].casefold() for b in build_sets() for slot in b["slots"]
                   if not slot["optional"] and slot["role"] not in ("ple", "shard2")
                   for p in slot["pins"]}
        repos = []
        for x in metadata("?" + urlencode(params, doseq=True)):
            if x.get("gated") or x.get("private"):
                continue
            info = x.get("gguf") or {}
            tags = x.get("tags") or []
            def tag(prefix):
                return next((v[len(prefix):] for v in tags if v.startswith(prefix)), "")
            names = [i["rfilename"] for i in x.get("siblings", [])
                     if i["rfilename"].lower().endswith(".gguf")]
            lower = " ".join(names).lower()
            main = [f for f in names if not re.search(r"mmproj|dflash|(?:^|[-_/])mtp\b|projector", f, re.I)]
            quants = set()
            for f in main:
                hits = re.findall(r"(?<![a-z0-9])(?:UD-)?(?:I?Q[0-9](?:_[A-Z0-9]+)*|BF16|F16|F32|MXFP4)(?![a-z0-9])", f.upper(), re.I)
                if hits:
                    quants.add(hits[0])
            base_model = tag("base_model:quantized:") or tag("base_model:")
            vision = "mmproj" in lower or "image-text-to-text" in tags or "vision" in tags
            searchable = " ".join([x["id"], *tags, lower, info.get("architecture") or "", "vision" if vision else ""]).casefold()
            if not all(term.casefold() in searchable for term in terms[1:]):
                continue
            repos.append(dict(id=x["id"], downloads=x.get("downloads", 0), likes=x.get("likes", 0),
                              updated=(x.get("lastModified") or "")[:10], task=x.get("pipeline_tag"),
                              architecture=info.get("architecture"), params=info.get("total"),
                              context=info.get("context_length"), license=tag("license:"),
                              original=base_model, vision=vision, mtp="mtp" in lower,
                              candidate=any(Path(f).name.casefold() in catalog for f in main),
                              quants=sorted(quants), count=len(names)))
        return dict(repos=repos, query=args[0], sort=order)

    repo = args[0]
    if not re.fullmatch(r"[\w-][\w.-]*/[\w-][\w.-]*", repo):
        raise ValueError("Invalid repository")
    rev = ""
    if action == "fetch":
        if not re.fullmatch("[a-f0-9]{40}", args[1]):
            raise ValueError("Invalid revision")
        rev = "/revision/" + args[1]
    data = metadata("/" + quote(repo) + rev + "?blobs=true")
    sha = data["sha"]
    if not re.fullmatch("[a-f0-9]{40}", sha) or (rev and sha != args[1]):
        raise ValueError("Invalid revision")
    dest = base / "huggingface" / repo / sha
    pins = {p["sha"] for b in build_sets() for slot in b["slots"] for p in slot["pins"] if p["sha"]}
    groups = {}
    for entry in data["siblings"]:
        path = entry["rfilename"]
        digest = (entry.get("lfs") or {}).get("sha256") or ""
        if not path.lower().endswith(".gguf") or not re.fullmatch("[a-f0-9]{64}", digest):
            continue
        if any(not re.fullmatch(r"[\w-][\w. ()+-]*", part) or part.endswith((" ", ".")) or Path(part).is_reserved()
               for part in path.split("/")):
            continue
        name = re.sub(r"-\d{5}-of-(\d{5})\.gguf$", r"-of-\1.gguf", path)
        groups.setdefault(name, []).append((path, entry["size"], digest))
    choices = []
    for name, parts in groups.items():
        match = re.search(r"-of-(\d{5})\.gguf$", name)
        if match and len(parts) != int(match[1]):
            continue
        choices.append(dict(name=name, size=sum(p[1] for p in parts), count=len(parts),
                            known=all(p[2] in pins for p in parts)))
    choices.sort(key=lambda i: (not i["known"], i["size"]))
    if action == "files":
        return dict(repo=repo, sha=sha, files=choices, folder=str(dest),
                    free=shutil.disk_usage(base if base.exists() else base.parent).free)

    choice = next(i for i in choices if i["name"] == args[2])
    total = choice["size"]
    if total > shutil.disk_usage(base if base.exists() else base.parent).free:
        raise ValueError("Not enough free disk space")
    import threading
    import tempfile
    stop = threading.Event()
    def watch():
        import os
        os.read(0, 1)
        stop.set()
    threading.Thread(target=watch, daemon=True).start()
    done = 0
    last = 0
    for path, size, digest in groups[choice["name"]]:
        target = dest / path
        if stop.is_set():
            raise ValueError("Cancelled")
        if not target.resolve().is_relative_to(base.resolve()) or target.is_symlink():
            raise ValueError("Invalid destination")
        target.parent.mkdir(parents=True, exist_ok=True)
        if target.exists():
            with target.open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                    raise ValueError("Existing file differs: " + path)
            done += size
            continue
        h = hashlib.sha256()
        written = 0
        url = hub + quote(repo) + "/resolve/" + sha + "/" + quote(path)
        with urlopen(url, timeout=45) as stream, tempfile.NamedTemporaryFile(dir=target.parent, delete=False, suffix=".part") as out:
            tmp = Path(out.name)
            try:
                while chunk := stream.read(1 << 20):
                    if stop.is_set():
                        raise ValueError("Cancelled")
                    written += len(chunk)
                    if written > size:
                        raise ValueError("File too large")
                    out.write(chunk)
                    h.update(chunk)
                    if time.monotonic() - last > 0.4:
                        print(json.dumps(dict(progress=(done + written) / total)), flush=True)
                        last = time.monotonic()
                if written != size or h.hexdigest() != digest:
                    raise ValueError("SHA-256 mismatch")
                out.close()
                tmp.rename(target)
            finally:
                out.close()
                tmp.unlink(missing_ok=True)
        done += size
    return dict(saved=str(dest))


def main(action, *args):
    if action in ("search", "files", "fetch"):
        return hf(action, *args)
    if action in ("pause", "resume", "cancel"):
        {"pause": queue.pause, "resume": queue.resume, "cancel": queue.cancel}[action](args[0])
    if action in ("list", "pause", "resume", "cancel"):
        return queue.list_items()

    from strata_cli.launch.catalog import Catalog
    c = Catalog(src=terminal)
    c.data_dir = c.strata.data_dir = lambda: base
    hw = c.hardware()
    free = shutil.disk_usage(base if base.exists() else base.parent).free
    hw["disk_free_gb"] = free / 1e9
    bundles = dict(packages(c))
    rows = []
    for r in c.rows(hw):
        if r.custom or not r.offered:
            continue
        files = bundles.get(r.key, [])
        required = sum(f["bytes"] for f in files if not f["optional"])
        extra = sum(f["bytes"] for f in files if f["optional"])
        if action == "add" and r.key == tuple(args[:2]) and required:
            selected = [f for f in files if not f["optional"] or args[2] == "yes"]
            if sum(f["bytes"] for f in selected) > free:
                raise ValueError("Not enough free disk space")
            for job in queue.list_items()["items"]:
                if (job["family"], job["model"]) == r.key and job["state"] in ("running", "paused", "verifying", "queued"):
                    raise ValueError("Already in the queue")
            for f in selected:
                dest = Path(f["to"])
                if dest.exists() and dest.stat().st_size != f["bytes"]:
                    raise ValueError("File size conflict: " + str(dest))
                dest.parent.mkdir(parents=True, exist_ok=True)
            queue.add(r.title, selected, family=r.family, model=r.model)
            return queue.list_items()
        rows.append(dict(title=r.title, family=r.family, model=r.model, fit=r.verdict,
                         images=r.images, installed=r.installed, experimental=r.experimental,
                         ram=r.need_ram_gb, vram=r.need_vram_gb,
                         size=required or int(r.download_gb * 1e9), extra=extra, direct=bool(required)))
    if action != "catalog":
        raise ValueError("No verified package for this model")
    return dict(rows=rows, free=free, folder=str(base / "models"))


print(json.dumps(main(*sys.argv[2:])))
