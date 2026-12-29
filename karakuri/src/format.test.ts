import { describe, expect, it } from "vitest";
import { byAuthor, sorted } from "./format";
import type { TrackedApp } from "./types";

const app = (name: string, repository: string, updatedAt: number | null = null, releasedAt: string | null = null) => ({ name, repository, updatedAt, releasedAt }) as TrackedApp;

describe("sorting the library", () => {
  const apps = [app("Zed", "Beta/zed", 5, "2026-01-02T00:00:00Z"), app("Unknown", "alpha/unknown"), app("Atom", "beta/atom", 9, "2025-12-31T00:00:00Z"), app("Edit", "alpha/edit")];
  const names = (list: readonly TrackedApp[]) => list.map((each) => each.name);

  it("puts the newest first, and what isn't known last by name", () => {
    expect(names(sorted(apps, "name"))).toEqual(["Atom", "Edit", "Unknown", "Zed"]);
    expect(names(sorted(apps, "lastUpdated"))).toEqual(["Atom", "Zed", "Edit", "Unknown"]);
    expect(names(sorted(apps, "latestRelease"))).toEqual(["Zed", "Atom", "Edit", "Unknown"]);
  });

  it("keeps an author's apps together, however the name is written", () => {
    expect(byAuthor(apps).map((group) => names(group.apps))).toEqual([["Edit", "Unknown"], ["Atom", "Zed"]]);
  });
});
