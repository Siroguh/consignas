"""Build an installable archive containing only the integration files."""

from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).parent
COMPONENT = ROOT.parents[1] / "custom_components" / "registros_camaras_v2"


def build():
    destination = ROOT / "dist" / "registros_camaras_v2.zip"
    destination.parent.mkdir(exist_ok=True)
    with ZipFile(destination, "w", ZIP_DEFLATED) as archive:
        for path in sorted(COMPONENT.rglob("*")):
            if (
                path.is_file()
                and path.suffix in (".py", ".json", ".js", ".yaml")
                and "__pycache__" not in path.parts
            ):
                archive.write(path, path.relative_to(COMPONENT.parent.parent))
    return destination


if __name__ == "__main__":
    print(build())
