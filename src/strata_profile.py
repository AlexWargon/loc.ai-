"""Register a named runtime profile without starting or stopping a model."""
import sys
from pathlib import Path

terminal, name, config = sys.argv[1:]
sys.path.insert(0, terminal)
from strata_control import profiles

source = Path(config).resolve(strict=True)
if not profiles._path(name).exists():
    profiles.create(name, str(source))
else:
    current, _ = profiles.load(name)
    if Path(current['source_config']).resolve() != source:
        raise RuntimeError('Saved profile points at a different model configuration')
