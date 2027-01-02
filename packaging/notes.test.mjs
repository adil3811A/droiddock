import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { change, pullRequests, withFiles } from "./notes.mjs";

const files = [
  "DroidDock-1.1.0-1.aarch64.rpm",
  "DroidDock-1.1.0-1.x86_64.rpm",
  "DroidDock-1.1.0-aarch64.AppImage",
  "DroidDock-1.1.0-x86_64.AppImage",
  "DroidDock_1.1.0_amd64.deb",
  "DroidDock_1.1.0_arm64.deb",
  "DroidDock_1.1.0_universal.dmg",
  "DroidDock_1.1.0_x64-setup.exe",
];

test("says what a pull request changes for the user, and leaves the rest out", () => {
  const body =
    "Before: The screen was empty.\r\n\r\nAfter: The screen plays.\r\nIt says why if not.\r\n\r\n**How**\r\n\r\nDetails";
  expect(change({ title: "Play the live screen on Fedora", body })).toBe(
    "- **Play the live screen on Fedora.** The screen plays. It says why if not.",
  );
  expect(change({ title: "Fix a typo.", body: null })).toBe("- **Fix a typo.**");
  expect(change({ title: "Faster tests", body: "After: Same.\n\nRelease note: none" })).toBeNull();
});

test("finds the pull requests, oldest first and each once", () => {
  const titles = [
    "Merge pull request #12 from me/b",
    "A commit for issue #4",
    "Copy logs (#11)",
    "Merge pull request #12 from me/b",
  ];
  expect(pullRequests(titles)).toEqual([12, 11].reverse());
});

test("the part for every release names each file that is built, and only those", () => {
  const text = readFileSync("release-notes/every-release.md", "utf8");
  const filled = withFiles(text, files);
  for (const file of files) expect(filled).toContain(`\`${file}\``);
  expect(filled).not.toMatch(/[{}]/);
  expect(() => withFiles(text, files.slice(1))).toThrow("rpm file for aarch64, but it was not built");
  expect(() => withFiles(text, [...files, "DroidDock.zip"])).toThrow("what these are for: DroidDock.zip");
});
