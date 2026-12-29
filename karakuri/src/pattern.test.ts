import { describe, expect, it } from "vitest";
import { buildPattern, changingParts, splitName } from "./pattern";

const words = (name: string) => splitName(name).filter((part) => part.word).map((part) => part.text);

describe("patterns made of parts", () => {
  it("keeps a version in one part", () => {
    expect(words("Example.Studio.694a.-.Windows.zip")).toEqual(["Example", "Studio", "694a", "Windows"]);
    expect(words("App-v1.2.0-x64.zip")).toEqual(["App", "v", "1.2.0", "x64"]);
    expect(words("ImageGlass_9.3.2.520_x64.zip")).toEqual(["ImageGlass", "9.3.2.520", "x64"]);
  });

  it("goes from parts to a pattern and back", () => {
    const parts = splitName("App-v1.2.0-x64.zip");
    const changing = changingParts(parts, "app-v*-x64.zip")!;
    expect(buildPattern(parts, changing)).toBe("App-v*-x64.zip");
    expect(buildPattern(parts, new Set())).toBe("App-v1.2.0-x64.zip");
  });

  it("says when parts can't show a pattern", () => {
    const parts = splitName("App-v1.2.0-x64.zip");
    for (const pattern of ["*.zip", "App-v1.*-x64.zip", "Other-*.zip", ""]) expect(changingParts(parts, pattern)).toBeNull();
  });
});
