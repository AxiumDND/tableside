import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  nativeUpdateOffer,
  pickNativeRelease,
  type NativeRelease,
} from "./nativeRelease";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const require = createRequire(import.meta.url);

interface UpdateInfo {
  version: string;
  tag?: string;
  files: { url: string; sha512: string; size: number }[];
}

interface Provider {
  getLatestVersion(): Promise<UpdateInfo>;
  resolveFiles(
    info: UpdateInfo,
  ): { url: URL; info: UpdateInfo["files"][number] }[];
}

const manifests = ["latest.yml", "latest-linux.yml"] as const;

function nativeRelease(prerelease: boolean): NativeRelease {
  const names = [
    ...manifests,
    "Tableside_1.9.0_x64-setup.exe",
    "Tableside_1.9.0_amd64.deb",
    "Tableside_1.9.0_x86_64.AppImage",
    "Tableside-Player_1.9.0_x64-setup.exe",
    "Tableside-Player_1.9.0_amd64.deb",
    "Tableside-Player_1.9.0_x86_64.AppImage",
  ];
  return {
    tag_name: "v1.9.0",
    prerelease,
    assets: names.map((name) => ({
      name,
      browser_download_url: `https://github.com/AxiumDND/tableside/releases/download/v1.9.0/${name}`,
      size: 1,
    })),
  };
}

describe("compatibility manifests for older Electron versions", () => {
  for (const prerelease of [true, false]) {
    for (const beta of [false, true]) {
      for (const platform of ["win32", "linux"] as const) {
        it(`offers Electron v1.8.44 on ${platform}, beta=${beta}, prerelease=${prerelease}`, async () => {
          const { GitHubProvider } =
            require("electron-updater/out/providers/GitHubProvider.js") as {
              GitHubProvider: new (
                options: object,
                updater: object,
                runtime: object,
              ) => Provider;
            };
          const { parse } = require("semver") as {
            parse(version: string): object;
          };
          const latest = prerelease ? "v1.8.44" : "v1.9.0";
          const executor = {
            request: async (options: { path: string }) => {
              const pathname = new URL(options.path, "https://github.com")
                .pathname;
              if (pathname.endsWith("/releases.atom")) {
                const entries = ["v1.9.0", "v1.8.44"]
                  .map(
                    (tag) =>
                      `<entry><link rel="alternate" href="https://github.com/AxiumDND/tableside/releases/tag/${tag}"/><title>${tag}</title></entry>`,
                  )
                  .join("");
                return `<feed>${entries}</feed>`;
              }
              if (pathname.endsWith("/releases/latest"))
                return JSON.stringify({ tag_name: latest });
              const match =
                /\/download\/(v1\.9\.0|v1\.8\.44)\/(latest(?:-linux)?\.yml)$/.exec(
                  pathname,
                );
              if (!match) throw new Error(`Unexpected request: ${pathname}`);
              const text = readFileSync(
                join(ROOT, ".github/legacy-electron", match[2]),
                "utf8",
              );
              return match[1] === "v1.8.44"
                ? text.replaceAll("../v1.8.44/", "")
                : text;
            },
          };
          const provider = new GitHubProvider(
            { provider: "github", owner: "AxiumDND", repo: "tableside" },
            {
              channel: null,
              allowPrerelease: beta,
              currentVersion: parse("1.8.43"),
            },
            { executor, platform },
          );
          const info = await provider.getLatestVersion();
          expect(info.version).toBe("1.8.44");
          const files = provider.resolveFiles(info);
          const expected =
            platform === "win32"
              ? ["Tableside-Setup-1.8.44.exe"]
              : ["Tableside-1.8.44.AppImage", "Tableside-1.8.44.deb"];
          expect(files.map((file) => file.url.href)).toEqual(
            expected.map(
              (name) =>
                `https://github.com/AxiumDND/tableside/releases/download/v1.8.44/${name}`,
            ),
          );
          for (const file of files) {
            expect(Buffer.from(file.info.sha512, "base64")).toHaveLength(64);
            expect(file.info.size).toBeGreaterThan(0);
          }

          const release = nativeRelease(prerelease);
          const picked = pickNativeRelease([release], beta ? "beta" : "stable");
          if (prerelease && !beta) {
            expect(picked).toBeNull();
          } else {
            expect(picked).toBe(release);
            const kind = platform === "win32" ? "deb" : "appimage";
            expect(
              nativeUpdateOffer(release, platform, kind, "1.8.44")?.version,
            ).toBe("1.9.0");
            expect(
              nativeUpdateOffer(release, platform, kind, "1.9.0"),
            ).toBeNull();
          }
        });
      }
    }
  }

  it("requires both compatibility manifests before publishing and promoting", () => {
    const release = readFileSync(
      join(ROOT, ".github/workflows/release.yml"),
      "utf8",
    );
    const publish = release.slice(release.indexOf("  publish-native:"));
    const add = publish.indexOf("native-release.mjs legacy release-assets");
    expect(add).toBeGreaterThan(publish.indexOf("native-release.mjs verify"));
    expect(publish.indexOf("softprops/action-gh-release")).toBeGreaterThan(add);

    const promote = readFileSync(
      join(ROOT, ".github/workflows/promote-release.yml"),
      "utf8",
    );
    const verify = promote.indexOf("native-release.mjs verify-legacy");
    expect(verify).toBeGreaterThan(-1);
    expect(promote.indexOf("gh release edit")).toBeGreaterThan(verify);

    const dir = mkdtempSync(join(tmpdir(), "tableside-legacy-"));
    try {
      const run = () =>
        spawnSync(process.execPath, [
          join(ROOT, "scripts/native-release.mjs"),
          "verify-legacy",
          dir,
        ]).status;
      copyFileSync(
        join(ROOT, ".github/legacy-electron/latest.yml"),
        join(dir, "latest.yml"),
      );
      expect(run()).toBe(1);
      copyFileSync(
        join(ROOT, ".github/legacy-electron/latest-linux.yml"),
        join(dir, "latest-linux.yml"),
      );
      expect(run()).toBe(0);
      writeFileSync(join(dir, "latest.yml"), "version: 1.9.0\n");
      expect(run()).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
