"""Check UTF-8 text, the founding document hash, and local Markdown link targets."""
import re
from urllib.parse import unquote, urlsplit

from demo_support import ROOT
from verify import source_manifest

FOUNDING_SHA256 = "85f86d451490dcbd13be07caba5a685ec2ee0ee2f31e39bf191d4e4a5e8af040"
manifest = source_manifest(ROOT)
if manifest.get("docs/FOUNDING_PROMPT.md") != FOUNDING_SHA256:
    raise RuntimeError("founding document differs from the original attachment")
links = texts = 0
for name in manifest:
    path = ROOT / name
    if path.suffix not in {".md", ".json", ".py", ".rs", ".origin", ".toml", ".yml", ".yaml", ".txt"}:
        continue
    source = path.read_text(encoding="utf-8")
    texts += 1
    if path.suffix != ".md" or name == "docs/FOUNDING_PROMPT.md":
        continue
    for target in re.findall(r"!?\[[^\]]*\]\(([^)]+)\)", source):
        target = target.strip().removeprefix("<").removesuffix(">")
        parts = urlsplit(target)
        if parts.scheme or parts.netloc or not parts.path:
            continue
        local = path.parent / unquote(parts.path)
        if not local.exists():
            raise RuntimeError(f"broken local Markdown link: {name}: {target}")
        links += 1
print(f"Source audit: {texts} UTF-8 texts, {links} local link targets, original founding SHA-256 verified.")
print("Markdown anchors and remote URLs are not checked.")
