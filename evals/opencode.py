"""Runs one of loc.ai's eval tasks through OpenCode on the model loaded in
Strata, set up and judged exactly as for loc.ai: the same project, the same
task text, the same hidden tests (`evals::tests::external` in src/evals.rs).

    python evals/opencode.py                 # «Склеп», one run
    python evals/opencode.py --runs 3        # three runs
    python evals/opencode.py --smoke         # does OpenCode reach Strata at all
    python evals/opencode.py --dry           # the pipeline without an agent (0 of 14)

Run it in desktop-src with the model loaded. Each run goes to
..\\build-cache\\evals\\opencode-<time>\\: the project, OpenCode's events
(events.jsonl) and log, the verdict (result.json), and report.md for all.
Your own OpenCode config is not touched: the Strata provider comes from a
file of its own, given by OPENCODE_CONFIG.
"""
import argparse
import datetime
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent  # desktop-src
CACHE = SRC.parent / "build-cache"
STRATA = "http://127.0.0.1:8081"


def get(path):
    with urllib.request.urlopen(STRATA + path, timeout=10) as r:
        return json.loads(r.read().decode("utf-8"))


def opencode_exe():
    found = shutil.which("opencode")
    if not found:
        sys.exit("OpenCode is not installed (npm i -g opencode-ai)")
    # The npm shim goes through cmd.exe, which mangles a prompt with quotes,
    # <, > and &: call the executable itself.
    shim = Path(found)
    exe = shim.parent / "node_modules" / "opencode-ai" / "bin" / "opencode.exe"
    return str(exe if exe.exists() else shim)


def cargo_step(step, project, task):
    env = dict(os.environ, CARGO_HOME=str(CACHE / "cargo"), LOCAI_EVAL_STEP=step, LOCAI_EVAL_DIR=str(project), LOCAI_EVAL_TASK=task)
    env.pop("NO_COLOR", None)
    out = subprocess.run(
        ["cargo", "test", "--offline", "evals::tests::external", "--", "--ignored", "--exact", "--nocapture"],
        cwd=SRC, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if out.returncode != 0:
        sys.exit(f"cargo {step} failed:\n{out.stdout[-2000:]}\n{out.stderr[-2000:]}")


def write_config(folder, model, context, output):
    config = {
        "$schema": "https://opencode.ai/config.json",
        "autoupdate": False,
        "share": "disabled",
        "provider": {
            "strata": {
                "name": "Strata (loc.ai)",
                "npm": "@ai-sdk/openai-compatible",
                "options": {"baseURL": STRATA + "/v1"},
                "models": {model: {"name": "Strata local model", "tool_call": True, "limit": {"context": context, "output": output}}},
            }
        },
        "model": f"strata/{model}",
        # As loc.ai's eval: everything allowed in the task folder, no web.
        "permission": {"edit": "allow", "bash": "allow", "webfetch": "deny"},
    }
    path = folder / "opencode.config.json"
    path.write_text(json.dumps(config, indent=2), encoding="utf-8")
    return path


def run_opencode(exe, config, model, project, prompt, timeout, events, log):
    env = dict(os.environ, OPENCODE_CONFIG=str(config))
    args = [exe, "run", "--model", f"strata/{model}", "--dir", str(project), "--format", "json", "--dangerously-skip-permissions", prompt]
    start = time.monotonic()
    with open(events, "w", encoding="utf-8") as out, open(log, "w", encoding="utf-8") as err:
        child = subprocess.Popen(args, cwd=project, env=env, stdout=out, stderr=err, stdin=subprocess.DEVNULL)
        try:
            child.wait(timeout=timeout)
            timed_out = False
        except subprocess.TimeoutExpired:
            # It may have started shells of its own: the whole tree.
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(child.pid)], capture_output=True)
            child.wait()
            timed_out = True
    return time.monotonic() - start, child.returncode, timed_out


def summarize(events):
    """Tool calls, tokens and the final text from OpenCode's JSON events,
    as far as they can be read."""
    tools, tokens, text = 0, 0, []
    for line in Path(events).read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        kind = str(event.get("type", ""))
        part = event.get("part") or {}
        if kind.startswith("tool"):
            tools += 1
        if kind == "text" and part.get("text"):
            text.append(part["text"])
        used = part.get("tokens") or {}
        if isinstance(used, dict):
            tokens += int(used.get("output", 0) or 0) + int(used.get("reasoning", 0) or 0)
    return tools, tokens, "\n\n".join(text)


def main():
    # ✅ and Russian on a cp1251 console or a pipe.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--runs", type=int, default=1)
    p.add_argument("--task", default="crypt-roguelike")
    p.add_argument("--timeout", type=int, default=1800, help="seconds per run, as loc.ai's big tasks")
    p.add_argument("--output", type=int, default=8192, help="output token limit given to OpenCode")
    p.add_argument("--smoke", action="store_true", help="one short request through OpenCode, no task")
    p.add_argument("--dry", action="store_true", help="prepare and judge without an agent")
    a = p.parse_args()

    stamp = datetime.datetime.now().strftime("%Y-%m-%d_%H-%M")
    folder = CACHE / "evals" / f"opencode-{stamp}"
    folder.mkdir(parents=True, exist_ok=True)

    if not a.dry:
        try:
            health = get("/health")
            model = get("/v1/models")["data"][0]["id"]
        except Exception as e:
            sys.exit(f"Strata is not answering on {STRATA}: load the model in loc.ai first ({e})")
        context = int(health.get("max_context") or 32768)
        exe = opencode_exe()
        config = write_config(folder, model, context, a.output)
        print(f"Strata: {model}, context {context}; OpenCode: {exe}")

    if a.smoke:
        project = folder / "smoke"
        project.mkdir(exist_ok=True)
        seconds, code, timed_out = run_opencode(exe, config, model, project, "Ответь одним словом: готово.", 180, folder / "smoke.jsonl", folder / "smoke.log")
        _, _, text = summarize(folder / "smoke.jsonl")
        print(f"exit {code}{' (timed out)' if timed_out else ''}, {seconds:.0f} s: {text.strip()[:300] or '(no text; see ' + str(folder / 'smoke.log') + ')'}")
        return

    rows = []
    for n in range(1, a.runs + 1):
        project = folder / (a.task if a.runs == 1 else f"{a.task}-{n}")
        cargo_step("prepare", project, a.task)
        prompt = project.with_name(project.name + ".prompt.txt").read_text(encoding="utf-8")
        print(f"… run {n} of {a.runs}: {project}")
        seconds, code, timed_out, tools, tokens = 0.0, 0, False, 0, 0
        if not a.dry:
            events = project.with_name(project.name + ".events.jsonl")
            seconds, code, timed_out = run_opencode(exe, config, model, project, prompt, a.timeout, events, project.with_name(project.name + ".opencode.log"))
            tools, tokens, text = summarize(events)
            project.with_name(project.name + ".answer.md").write_text(text, encoding="utf-8")
        cargo_step("judge", project, a.task)
        result = json.loads(project.with_name(project.name + ".result.json").read_text(encoding="utf-8"))
        end = "timed out" if timed_out else f"exit {code}"
        row = f"| {n} | {result['hidden_passed']}/{result['hidden_total']} | {'✅' if result['ok'] else '❌'} | {seconds:.0f} | {tools} | {tokens} | {end} | {result['why'][:200]} |"
        print(row)
        rows.append(row)

    title = "dry run, no agent" if a.dry else f"OpenCode on {model}"
    report = f"# {a.task}: {title}\n\n{stamp}\n\n| Run | Hidden tests | Verdict | Time, s | Tool events | Output tokens | End | Why |\n|---:|---:|---|---:|---:|---:|---|---|\n" + "\n".join(rows) + "\n"
    (folder / "report.md").write_text(report, encoding="utf-8")
    print(f"\nReport: {folder / 'report.md'}")


if __name__ == "__main__":
    main()
