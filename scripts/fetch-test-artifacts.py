import hashlib
import json
import os
import sys
import urllib.request
from pathlib import Path

VERSION_MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
FABRIC_META = "https://meta.fabricmc.net/v2"
FABRIC_MAVEN = "https://maven.fabricmc.net"
TARGETS = {
    "1.21.1": {"yarn": "1.21.1+build.3", "fabric_api": "0.116.18+1.21.1"},
    "1.21.11": {"yarn": "1.21.11+build.6", "fabric_api": "0.141.6+1.21.11"},
    "26.1.2": {"yarn": None, "fabric_api": "0.155.3+26.1.2"},
}
LOADER = "0.20.1"


def fetch(url: str) -> bytes:
    if not url.startswith("https://"):
        raise SystemExit(f"refusing non-HTTPS URL {url}")
    with urllib.request.urlopen(url, timeout=120) as response:
        return response.read()


def sha1(data: bytes) -> str:
    return hashlib.sha1(data).hexdigest()


def store(path: Path, url: str, expected_sha1: str | None = None) -> bytes:
    if path.exists():
        data = path.read_bytes()
        if expected_sha1 is None or sha1(data) == expected_sha1:
            return data
    data = fetch(url)
    if expected_sha1 is None and url.startswith(FABRIC_MAVEN):
        expected_sha1 = fetch(f"{url}.sha1").decode().split()[0]
    if expected_sha1 is not None and sha1(data) != expected_sha1:
        raise SystemExit(f"{url}: SHA-1 {sha1(data)} does not match {expected_sha1}")
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".partial")
    temporary.write_bytes(data)
    temporary.replace(path)
    return data


def maven(coordinate_path: str) -> str:
    return f"{FABRIC_MAVEN}/{coordinate_path}"


def main() -> None:
    root = Path(os.environ.get("MODULUS_TEST_ARTIFACTS", Path.home() / ".cache" / "modulus-test-artifacts"))
    root.mkdir(parents=True, exist_ok=True)
    manifest = json.loads(store(root / "version_manifest_v2.json", VERSION_MANIFEST))
    libraries: list[str] = []
    for version_id, target in TARGETS.items():
        entry = next(version for version in manifest["versions"] if version["id"] == version_id)
        version = json.loads(store(root / version_id / "version.json", entry["url"], entry["sha1"]))
        client = version["downloads"]["client"]
        store(root / version_id / "client.jar", client["url"], client["sha1"])
        mappings = version["downloads"].get("client_mappings")
        if mappings:
            store(root / version_id / "client_mappings.txt", mappings["url"], mappings["sha1"])
        (root / version_id / "fabric-loaders.json").write_bytes(fetch(f"{FABRIC_META}/versions/loader/{version_id}"))
        if mappings:
            store(root / f"intermediary-{version_id}-v2.jar", maven(f"net/fabricmc/intermediary/{version_id}/intermediary-{version_id}-v2.jar"))
        if target["yarn"]:
            yarn = target["yarn"]
            store(root / f"yarn-{yarn}-v2.jar", maven(f"net/fabricmc/yarn/{yarn}/yarn-{yarn}-v2.jar"))
        for library in version["libraries"]:
            artifact = library.get("downloads", {}).get("artifact")
            classifier = library["name"].split(":")[3] if library["name"].count(":") >= 3 else ""
            if library.get("rules") or not artifact or classifier.startswith("natives"):
                continue
            store(root / "minecraft-libraries" / artifact["path"], artifact["url"], artifact["sha1"])
            if artifact["path"] not in libraries:
                libraries.append(artifact["path"])
        print(f"{version_id}: Java {version['javaVersion']['majorVersion']}, {len(version['libraries'])} libraries listed")
    (root / "minecraft-libraries.json").write_text(json.dumps(sorted(libraries)))

    store(root / "fabric-loader.jar", maven(f"net/fabricmc/fabric-loader/{LOADER}/fabric-loader-{LOADER}.jar"))
    slf4j = next(path for path in libraries if path.startswith("org/slf4j/slf4j-api/"))
    (root / "slf4j-api.jar").write_bytes((root / "minecraft-libraries" / slf4j).read_bytes())
    (root / "minecraft.jar").write_bytes((root / "1.21.11" / "client.jar").read_bytes())
    lifecycle = "net/fabricmc/fabric-api/fabric-lifecycle-events-v1/2.6.15+4ebb5c083e/fabric-lifecycle-events-v1-2.6.15+4ebb5c083e.jar"
    store(root / "fabric-lifecycle-events.jar", maven(lifecycle))
    print(f"artifacts ready in {root} ({len(libraries)} library JARs)")


if __name__ == "__main__":
    sys.exit(main())
