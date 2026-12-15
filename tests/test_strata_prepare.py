"""Preparation bridge regression tests; no network, engine or model weights."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

BRIDGE = (Path(__file__).resolve().parents[1] / "src/strata_prepare.py").read_text(encoding="utf-8")
FAKE_SETUP = r'''import json, os, sys
from pathlib import Path
def home(): return Path(os.environ["STRATA_INSTALL_DIR"])
def qwen4_gguf_fetch(args, role, folder, own, build):
    assert role == "mmproj" and not own
    path = folder / "mmproj.gguf"
    path.write_bytes(b"GGUFtest")
    return path
if __name__ == "__main__":
    def arg(k): return sys.argv[sys.argv.index(k)+1]
    assert "--no-start" in sys.argv
    config = {"custom":True, "custom_source":arg("--gguf-dir")}
    if arg("--vision") == "yes":
        path = arg("--gguf-file").removeprefix("mmproj=")
        assert Path(path).is_file()
        if not os.environ.get("DROP_VISION"):
            config["vision"] = {"mmproj":path}
    if arg("--mtp") == "on":
        rt = home()/"mtp-rt"
        rt.mkdir(exist_ok=True)
        for name in ("dense.bin","dense.txt","experts.bin","experts.txt"):
            if name != os.environ.get("DROP_MTP"):
                (rt/name).write_bytes(b"test")
        config.update(qwen4_mtp=str(rt), qwen4_mtp_mode="on")
    (home()/"strata-test-custom-build.json").write_text(json.dumps(config))
'''

class PreparationTests(unittest.TestCase):
    def run_bridge(self, mtp, vision, **overrides):
        with tempfile.TemporaryDirectory(prefix="locai-feature-bridge-") as temp:
            root = Path(temp)
            terminal = root/"terminal"; terminal.mkdir()
            install = root/"install"; install.mkdir()
            (terminal/"setup.py").write_text(FAKE_SETUP, encoding="utf-8")
            source = root/"model.gguf"; source.write_bytes(b"GGUFtest")
            env = dict(os.environ, STRATA_INSTALL_DIR=str(install), STRATA_CONTROL_INSTALL="1", **overrides)
            args = [sys.executable,"-I","-B","-c",BRIDGE,str(terminal),str(source),"Test",
                    "qwen4-35b-a3b","UD-IQ4_XS",str(root/"data"),"32768",mtp,vision]
            result = subprocess.run(args,env=env,capture_output=True,text=True)
            self.assertTrue(source.exists())
            return result

    def test_all_feature_combinations(self):
        for mtp in ("off","on"):
            for vision in ("no","yes"):
                with self.subTest(mtp=mtp, vision=vision):
                    result = self.run_bridge(mtp, vision)
                    self.assertEqual(result.returncode,0,result.stderr)
                    self.assertIn("LOCAI_CONFIG:",result.stdout)

    def test_requested_features_cannot_silently_disappear(self):
        for overrides in ({"DROP_VISION":"1"},{"DROP_MTP":"experts.bin"}):
            result = self.run_bridge("on","yes",**overrides)
            self.assertNotEqual(result.returncode,0)
            self.assertNotIn("LOCAI_CONFIG:",result.stdout)

if __name__ == "__main__":
    unittest.main()
