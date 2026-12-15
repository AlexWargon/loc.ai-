"""Prepare local weights through the installed setup, without starting a server."""
import json
import re
import subprocess
from types import SimpleNamespace
import sys
from pathlib import Path

terminal = Path(sys.argv[1]).resolve()
source, label, family, build, data, context, mtp, vision = sys.argv[2:]
if mtp not in ("on", "off") or vision not in ("yes", "no"):
    raise ValueError("Invalid MTP or Vision choice")
source_path = Path(source).resolve()
if not source_path.is_file() or source_path.suffix.lower() != ".gguf":
    raise ValueError("Select a local GGUF file")
match = re.fullmatch(r"(.+)-(\d{5})-of-(\d{5})\.gguf", source_path.name, re.I)
parts = [source_path]
if match:
    if int(match[2]) != 1:
        raise ValueError("Select the first GGUF shard")
    parts = [source_path.with_name(f"{match[1]}-{i:05d}-of-{int(match[3]):05d}.gguf") for i in range(1, int(match[3])+1)]
for part in parts:
    with part.open("rb") as stream:
        if stream.read(4) != b"GGUF":
            raise ValueError("Invalid GGUF: " + str(part))
sys.path.insert(0, str(terminal))
import setup

helper_args = []
if vision == 'yes' and family == 'qwen4-35b-a3b':
    # Local GGUF setup never downloads a missing projector itself. Fetch only
    # this helper through Strata's pinned downloader, then pass its exact path.
    helpers = Path(data).resolve() / 'helpers' / family
    helpers.mkdir(parents=True, exist_ok=True)
    projector = setup.qwen4_gguf_fetch(SimpleNamespace(gguf_file=None), 'mmproj', helpers, False, build)
    helper_args = ['--gguf-file', 'mmproj=' + str(projector)]
subprocess.run([sys.executable, '-u', str(terminal / 'setup.py'), '--yes', '--no-start',
                '--family', family, '--model', build, '--gguf-dir', source,
                '--custom-label', label, '--data-dir', data, '--context', context,
                '--vision', vision, '--mtp', mtp, '--port', '8081', *helper_args], check=True)
matches = []
for path in setup.home().glob('strata-*custom-*.json'):
    config = json.loads(path.read_text(encoding='utf-8-sig'))
    if config.get('custom') and Path(config.get('custom_source', '')).resolve() == Path(source).resolve():
        matches.append(path)
if not matches:
    raise RuntimeError('Prepared configuration not found')
path = max(matches, key=lambda p: p.stat().st_mtime_ns)
config = json.loads(path.read_text(encoding='utf-8-sig'))
config['locai_prepare_data'] = str(Path(data).resolve())
path.write_text(json.dumps(config, ensure_ascii=False, indent=2), encoding='utf-8')
if mtp == 'on':
    runtime = config.get('qwen4_mtp')
    if family == 'qwen4-35b-a3b':
        required = ('dense.bin', 'dense.txt', 'experts.bin', 'experts.txt')
        if (config.get('qwen4_mtp_mode') == 'off' or config.get('mtp') is False or not runtime
                or not all((Path(runtime) / name).is_file() and (Path(runtime) / name).stat().st_size > 0 for name in required)):
            raise RuntimeError('MTP was requested but Strata did not prepare a complete runtime. See the preparation log.')
    elif not (config.get('mtp') or config.get('drafting') == 'mtp'):
        raise RuntimeError('MTP was requested but not enabled by Strata. See the preparation log.')
if vision == 'yes':
    descriptor = config.get('vision') or {}
    if not descriptor.get('mmproj') or not Path(descriptor['mmproj']).is_file():
        raise RuntimeError('Vision was requested but Strata did not prepare a projector. See the preparation log.')
print('LOCAI_CONFIG:' + str(path), flush=True)
