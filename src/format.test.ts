import { describe, expect, it } from "vitest";
import { suggestName } from "./dialogs/create";
import { chartTop, errorText, size } from "./format";
import { wantedSize } from "./live/live-screen";
import { linePoints } from "./screens/charts";
import { filterLogs } from "./screens/logs";

describe("texts", () => {
  it("writes sizes short", () => {
    expect(size(1_500_000_000)).toBe("1.5 GB");
    expect(size(7_900_000)).toBe("7.9 MB");
    expect(size(412_000_000)).toBe("412 MB");
    expect(size(2_000_000_000)).toBe("2 GB");
    expect(size(0)).toBe("0 bytes");
  });

  it("suggests a name that is free", () => {
    expect(suggestName("Medium phone", "Android 16", [])).toBe("Medium phone 16");
    expect(suggestName("Medium phone", "Android 16", ["medium phone 16", "Medium phone 16 (2)"])).toBe(
      "Medium phone 16 (3)",
    );
  });

  it("always has words for an error", () => {
    expect(errorText("Plain")).toBe("Plain");
    expect(errorText(new Error("Inside"))).toBe("Inside");
    expect(errorText(undefined)).toContain("Try again");
  });
});

describe("charts", () => {
  it("puts a round number above everything", () => {
    expect(chartTop([118, 142], 128)).toBe(256);
    expect(chartTop([10], 128)).toBe(128);
    expect(chartTop([], 128)).toBe(128);
  });

  it("draws the newest value at the right edge", () => {
    const points = linePoints([0, 50, 100], 100).split(" ");
    expect(points.at(-1)).toBe("300.0,4.0");
    expect(points[0]?.endsWith(",52.0")).toBe(true);
  });
});

describe("the live picture", () => {
  it("is asked for at the size it is shown", () => {
    expect(wantedSize(620, 279, 1)).toBe(640);
    expect(wantedSize(620, 279, 2)).toBe(1280);
    expect(wantedSize(300, 900, 1)).toBe(960);
  });
});

describe("the log filter", () => {
  const line = (text: string, level: "info" | "error", tag = "flutter") => ({ id: 0, time: "", level, tag, text });
  const lines = [line("Item checked", "info"), line("Sync failed", "error", "Network")];

  it("finds text and tags, in any case", () => {
    expect(filterLogs(lines, "ITEM", false)).toEqual([lines[0]]);
    expect(filterLogs(lines, "network", false)).toEqual([lines[1]]);
    expect(filterLogs(lines, " ", false)).toBe(lines);
  });

  it("shows only errors", () => {
    expect(filterLogs(lines, "", true)).toEqual([lines[1]]);
    expect(filterLogs(lines, "item", true)).toEqual([]);
  });
});
