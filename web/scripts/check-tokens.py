"""Check the local checkout, including standalone CI without its sibling app."""
from pathlib import Path
from hashlib import sha256
import subprocess, sys
web = Path(__file__).resolve().parents[1]
css = web / 'src/product-design.tokens.css'
expected = (web / 'scripts/tokens.sha256').read_text().strip()
if sha256(css.read_bytes()).hexdigest() != expected:
    sys.exit('DRIFT: generated token mirror differs from pinned digest')
root = web.parents[1]
sync = root / 'tools/sync-tokens.py'
if sync.exists():
    subprocess.run([sys.executable, str(sync)], check=True)
