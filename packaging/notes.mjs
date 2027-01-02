// Writes the release notes of this version: what is new, how to install it and
// what to know. What is new comes from the pull requests that were merged since
// the last public release, or from release-notes/<version>.md if it is there.
//
// Usage: node packaging/notes.mjs <folder with the builds>
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** One line for a pull request, or null if it has nothing for users. */
export function change({ title, body }) {
  const text = (body ?? "").replaceAll("\r", "");
  if (/^release note: *none\b/im.test(text)) return null;
  const after = text.match(/(?:^|\n)\**After:?\**:?[ \t]*([\s\S]*?)(?:\n\s*\n|$)/i)?.[1].trim();
  const heading = `**${title.trim().replace(/\.$/, "")}.**`;
  return after ? `- ${heading} ${after.replace(/\s*\n\s*/g, " ")}` : `- ${heading}`;
}

/** The numbers of the pull requests in a list of commit titles, oldest first. */
export function pullRequests(titles) {
  const found = titles.map((t) => t.match(/^Merge pull request #(\d+) /)?.[1] ?? t.match(/\(#(\d+)\)$/)?.[1]);
  return [...new Set(found.filter(Boolean).map(Number))].reverse();
}

/** Puts the real file names in the text. A file that is missing, or one that
 * the text leaves out, is a mistake to stop at. */
export function withFiles(text, files) {
  const left = new Set(files);
  const filled = text.replace(/\{(\w+) (\w+)\}/g, (_, ending, computer) => {
    const file = files.find((f) => f.endsWith(`.${ending}`) && f.includes(computer));
    if (!file) throw new Error(`The notes name a ${ending} file for ${computer}, but it was not built`);
    left.delete(file);
    return file;
  });
  if (left.size > 0) throw new Error(`The notes do not say what these are for: ${[...left].join(", ")}`);
  return filled;
}

const run = (program, ...words) => execFileSync(program, words, { encoding: "utf8" }).trim();

function whatIsNew(version) {
  const byHand = `release-notes/${version}.md`;
  if (existsSync(byHand)) return readFileSync(byHand, "utf8").trim();
  // The newest public release. Drafts are not in this list.
  const last = run(
    "gh",
    "release",
    "list",
    "--exclude-drafts",
    "--limit",
    "1",
    "--json",
    "tagName",
    "--jq",
    ".[].tagName",
  );
  if (!last) throw new Error(`There is no earlier release to compare with, so write ${byHand}`);
  const titles = run("git", "log", "--format=%s", `${last}..HEAD`).split("\n");
  const list = pullRequests(titles)
    .map((number) => change(JSON.parse(run("gh", "pr", "view", String(number), "--json", "title,body"))))
    .filter(Boolean);
  if (list.length === 0) throw new Error(`Nothing for users was merged since ${last}`);
  return `## What is new\n\n${list.join("\n")}`;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { version } = JSON.parse(readFileSync("package.json", "utf8"));
  const other = readFileSync("Cargo.toml", "utf8").match(/^version = "(.*)"/m)?.[1];
  if (other !== version) throw new Error(`package.json says ${version}, but Cargo.toml says ${other}`);
  const files = readdirSync(process.argv[2]);
  console.log(
    `${whatIsNew(version)}\n\n${withFiles(readFileSync("release-notes/every-release.md", "utf8"), files).trim()}`,
  );
}
