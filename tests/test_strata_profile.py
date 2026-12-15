"""Exercise saved-profile registration against the installed Strata API."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
TERMINAL = (ROOT / "runtime/terminal/current").resolve()
PYTHON = TERMINAL / "python/python.exe"
BRIDGE = (ROOT / "desktop-src/src/strata_profile.py").read_text(encoding="utf-8")

class RuntimeProfileTests(unittest.TestCase):
    def test_named_profile_is_idempotent_and_rejects_another_source(self):
        with tempfile.TemporaryDirectory(prefix="locai-profile-test-") as temp:
            root = Path(temp)
            source = root / "model.json"
            source.write_text(json.dumps({"exe":"component:strata-q4-lite", "tokenizer":str(root), "args":[]}))
            env = dict(os.environ, STRATA_PROFILE_DIR=str(root/"profiles"))
            name = "locai-strata-regression"
            args = [str(PYTHON),"-I","-B","-c",BRIDGE,str(TERMINAL),name,str(source)]
            for _ in range(2):
                result = subprocess.run(args,env=env,capture_output=True,text=True)
                self.assertEqual(result.returncode,0,result.stderr)
            saved = json.loads((root/"profiles"/(name+".json")).read_text())
            self.assertEqual(saved["id"],name)
            self.assertEqual(Path(saved["source_config"]),source)
            probe = "import sys;sys.path.insert(0,sys.argv[1]);from strata_control import runtime,profiles; assert runtime._name(sys.argv[2])==sys.argv[2]; profiles.load(sys.argv[2])"
            result = subprocess.run([str(PYTHON),"-I","-B","-c",probe,str(TERMINAL),name],env=env,capture_output=True,text=True)
            self.assertEqual(result.returncode,0,result.stderr)
            other = root/"other.json"; other.write_text(source.read_text())
            result = subprocess.run(args[:-1]+[str(other)],env=env,capture_output=True,text=True)
            self.assertNotEqual(result.returncode,0)
            self.assertEqual(json.loads((root/"profiles"/(name+".json")).read_text()),saved)

if __name__ == "__main__":
    unittest.main()
