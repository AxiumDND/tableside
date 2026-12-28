import { createHash, createPublicKey, verify } from "node:crypto";
import {
  copyFileSync,
  createReadStream,
  mkdirSync,
  readFileSync,
  statSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

export function releaseKind(tag) {
  const match = /^v(\d+)\.(\d+)\.(\d+)(?:[-+][0-9A-Za-z.-]+)?$/.exec(tag);
  if (!match)
    throw new Error(`Expected a version tag such as v1.9.0, got ${tag}`);
  const major = Number(match[1]);
  const minor = Number(match[2]);
  if (major < 1 || (major === 1 && minor < 9)) return "electron";
  if (!/^v\d+\.\d+\.\d+$/.test(tag)) {
    throw new Error(
      `Native releases require a tag of the form v1.9.0, got ${tag}`,
    );
  }
  return "native";
}

function decodeText(text) {
  const trimmed = text.trim();
  return trimmed.includes("untrusted comment:")
    ? trimmed
    : Buffer.from(trimmed, "base64").toString("utf8");
}

export function readPublicKey(text) {
  const lines = decodeText(text).split(/\r?\n/);
  if (!lines[0]?.startsWith("untrusted comment: minisign public key:")) {
    throw new Error("native/updater.pub is not a minisign public key");
  }
  const bytes = Buffer.from(lines[1] ?? "", "base64");
  if (bytes.length !== 42 || bytes.subarray(0, 2).toString() !== "Ed") {
    throw new Error("native/updater.pub is not a minisign public key");
  }
  const der = Buffer.concat([
    Buffer.from("302a300506032b6570032100", "hex"),
    bytes.subarray(10),
  ]);
  return {
    id: bytes.subarray(2, 10),
    key: createPublicKey({ key: der, format: "der", type: "spki" }),
  };
}

export function expectedPackages(version, platform) {
  const suffixes = {
    windows: ["x64-setup.exe"],
    linux: ["amd64.deb", "x86_64.AppImage"],
  };
  const platforms = platform === "all" ? ["windows", "linux"] : [platform];
  if (platforms.some((p) => !suffixes[p]))
    throw new Error(`Unknown platform: ${platform}`);
  return platforms.flatMap((p) =>
    ["tableside", "tableside-player"].flatMap((app) =>
      suffixes[p].map((suffix) => ({
        app,
        name: `${app === "tableside" ? "Tableside" : "Tableside-Player"}_${version}_${suffix}`,
      })),
    ),
  );
}

export function checkVersions(root, tag) {
  if (releaseKind(tag) !== "native")
    throw new Error(`${tag} is not a native release tag`);
  const version = tag.slice(1);
  const files = [
    ["native/Cargo.toml", "workspace.package"],
    ["native/apps/tableside/Packager.toml", ""],
    ["native/apps/tableside-player/Packager.toml", ""],
  ];
  for (const [file, wanted] of files) {
    let section = "";
    let found;
    for (const line of readFileSync(join(root, file), "utf8").split(/\r?\n/)) {
      const header = /^\s*\[([^\]]+)\]\s*$/.exec(line);
      if (header) section = header[1];
      const match = /^\s*version\s*=\s*"([^"]+)"/.exec(line);
      if (match && section === wanted) found = match[1];
    }
    if (found !== version) {
      throw new Error(
        `${file} has version ${found ?? "(missing)"}, but the tag is ${tag}`,
      );
    }
  }
  readPublicKey(readFileSync(join(root, "native/updater.pub"), "utf8"));
  return version;
}

export async function verifySignature(
  packagePath,
  signaturePath,
  publicKeyText,
) {
  for (const path of [packagePath, signaturePath]) {
    let size = 0;
    try {
      const stat = statSync(path);
      if (stat.isFile()) size = stat.size;
    } catch {
      // Report missing and empty files the same way below.
    }
    if (size === 0) throw new Error(`Missing or empty release file: ${path}`);
  }
  const publicKey = readPublicKey(publicKeyText);
  const lines = decodeText(readFileSync(signaturePath, "utf8")).split(/\r?\n/);
  const signature = Buffer.from(lines[1] ?? "", "base64");
  const global = Buffer.from(lines[3] ?? "", "base64");
  const trusted = lines[2] ?? "";
  if (
    signature.length !== 74 ||
    global.length !== 64 ||
    !trusted.startsWith("trusted comment: ")
  ) {
    throw new Error(`Invalid signature file: ${signaturePath}`);
  }
  if (!signature.subarray(2, 10).equals(publicKey.id)) {
    throw new Error(
      `${signaturePath} was signed with a different key than native/updater.pub`,
    );
  }
  const algorithm = signature.subarray(0, 2).toString();
  let message;
  if (algorithm === "ED") {
    const hash = createHash("blake2b512");
    for await (const chunk of createReadStream(packagePath)) hash.update(chunk);
    message = hash.digest();
  } else if (algorithm === "Ed") {
    message = readFileSync(packagePath);
  } else {
    throw new Error(`Unsupported signature algorithm in ${signaturePath}`);
  }
  const sig = signature.subarray(10);
  const comment = Buffer.concat([
    sig,
    Buffer.from(trusted.slice("trusted comment: ".length)),
  ]);
  if (
    !verify(null, message, publicKey.key, sig) ||
    !verify(null, comment, publicKey.key, global)
  ) {
    throw new Error(`Signature verification failed for ${packagePath}`);
  }
}

export async function collectPackages({
  root = ROOT,
  tag,
  platform,
  output,
  input,
  publicKeyPath,
}) {
  if (releaseKind(tag ?? "") !== "native") {
    throw new Error(`Expected a native release tag, got ${tag ?? "(missing)"}`);
  }
  const version = tag.replace(/^v/, "");
  const publicKey = readFileSync(
    publicKeyPath ?? join(root, "native/updater.pub"),
    "utf8",
  );
  const packages = expectedPackages(version, platform);
  for (const pkg of packages) {
    const dir = input ?? join(root, "native/apps", pkg.app, "dist");
    const path = join(dir, pkg.name);
    await verifySignature(path, `${path}.sig`, publicKey);
  }
  if (output) {
    mkdirSync(output, { recursive: true });
    for (const pkg of packages) {
      const dir = input ?? join(root, "native/apps", pkg.app, "dist");
      for (const name of [pkg.name, `${pkg.name}.sig`]) {
        copyFileSync(join(dir, name), join(output, name));
      }
    }
  }
  return packages.map((pkg) => pkg.name);
}

const LEGACY_MANIFESTS = ["latest.yml", "latest-linux.yml"];

function legacyManifests(root = ROOT) {
  return LEGACY_MANIFESTS.map((name) => ({
    name,
    source: join(root, ".github", "legacy-electron", name),
  }));
}

async function addLegacyManifests(output) {
  for (const { name, source } of legacyManifests()) {
    const text = readFileSync(source, "utf8");
    const paths = [...text.matchAll(/^(?:path: | {2}- url: )(.+)$/gm)].map(
      (match) => match[1].trim(),
    );
    if (!/^version: 1\.8\.44$/m.test(text) || paths.length === 0) {
      throw new Error(`Invalid compatibility manifest: ${name}`);
    }
    for (const path of new Set(paths)) {
      const match = /^\.\.\/v1\.8\.44\/(Tableside-[A-Za-z0-9.-]+)$/.exec(path);
      if (!match) throw new Error(`Unexpected compatibility download: ${path}`);
      const url = `https://github.com/AxiumDND/tableside/releases/download/v1.8.44/${match[1]}`;
      const response = await fetch(url, { method: "HEAD", redirect: "follow" });
      if (!response.ok) {
        throw new Error(
          `Compatibility download returned ${response.status}: ${url}`,
        );
      }
    }
  }
  mkdirSync(output, { recursive: true });
  for (const { name, source } of legacyManifests()) {
    copyFileSync(source, join(output, name));
  }
}

function verifyLegacyManifests(input) {
  for (const { name, source } of legacyManifests()) {
    const actual = readFileSync(join(input, name));
    if (!actual.equals(readFileSync(source))) {
      throw new Error(`Compatibility manifest does not match: ${name}`);
    }
  }
}

async function main() {
  const [command, ...args] = process.argv.slice(2);
  if (command === "kind") {
    console.log(releaseKind(args[0] ?? ""));
  } else if (command === "preflight") {
    const version = checkVersions(ROOT, args[0] ?? "");
    if (!process.env.CARGO_PACKAGER_SIGN_PRIVATE_KEY?.trim()) {
      throw new Error(
        "CARGO_PACKAGER_SIGN_PRIVATE_KEY is required to publish a native release",
      );
    }
    console.log(
      `Native release ${version}: versions match and signing key is present`,
    );
  } else if (command === "collect") {
    const [tag, platform, output] = args;
    const names = await collectPackages({
      tag,
      platform,
      output: resolve(output),
    });
    console.log(`Verified signatures for:\n${names.join("\n")}`);
  } else if (command === "verify") {
    const [tag, input, publicKeyPath] = args;
    const names = await collectPackages({
      tag,
      platform: "all",
      input: resolve(input),
      publicKeyPath,
    });
    console.log(`Verified signatures for:\n${names.join("\n")}`);
  } else if (command === "legacy") {
    await addLegacyManifests(resolve(args[0]));
    console.log("Added compatibility manifests for Electron v1.8.44");
  } else if (command === "verify-legacy") {
    verifyLegacyManifests(resolve(args[0]));
    console.log("Verified compatibility manifests for Electron v1.8.44");
  } else {
    throw new Error(
      "Usage: native-release.mjs kind|preflight|collect|verify|legacy|verify-legacy ...",
    );
  }
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main().catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}
