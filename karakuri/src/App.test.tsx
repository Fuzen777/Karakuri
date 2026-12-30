import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

async function open(query = "") {
  vi.resetModules();
  window.history.replaceState(null, "", `/${query}`);
  const { prepareApi } = await import("./api");
  await prepareApi();
  const { App } = await import("./App");
  const { ContextMenuProvider, ToastProvider } = await import("@fuzen/ui/react");
  render(<ToastProvider><ContextMenuProvider><App /></ContextMenuProvider></ToastProvider>);
}

describe("App", () => {
  it("says when an update was interrupted, and when one goes on", async () => {
    await open("?resuming");
    expect(await screen.findByText("Update Interrupted")).toBeInTheDocument();
    expect(screen.getByText("Resuming, 21 MB of 62 MB")).toBeInTheDocument();
  });

  it("marks a Dev build, which never starts with Windows", async () => {
    await open("?dev");
    expect(await screen.findByText("Dev")).toHaveClass("fui-dev-pill");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(screen.getByText("Dev")).toBeInTheDocument();
    expect(screen.getByText("Karakuri Dev")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Check Now" })).not.toBeInTheDocument();
    expect(screen.queryByText("Start with Windows")).not.toBeInTheDocument();
  });

  it("shows what's new after an update, once", async () => {
    await open("?updated");
    expect(await screen.findByText("Find Apps in a Folder")).toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(screen.queryByText("Find Apps in a Folder")).not.toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(screen.queryByLabelText("Unseen updates")).not.toBeInTheDocument();
  });

  it("offers its own new version from the title bar", async () => {
    await open("?self=available");
    fireEvent.click(await screen.findByRole("button", { name: "Update v0.5.0 available" }));
    expect(screen.getByText("Pinned Apps")).toBeInTheDocument();
  });

  it("offers to add an app when the library is empty", async () => {
    await open("?empty");
    expect(await screen.findByText("No Apps Yet")).toBeInTheDocument();
  });

  it("walks through pending links and leaves unfinished suggestions on cancel", async () => {
    await open("?empty&pending");
    const { api } = await import("./api");
    const detect = vi.spyOn(api, "detect");
    const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
    fireEvent.click(await screen.findByRole("checkbox", { name: "maker/Lantern" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "studio/ClipCutter" }));
    click("Add Selected (2)…");
    const page = () => screen.getByRole("textbox", { name: "GitHub Page" });
    expect(page()).toHaveValue("https://github.com/maker/Lantern");
    expect(detect).not.toHaveBeenCalled();
    click("Detect");
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeEnabled());
    click("Next");
    click("Browse…");
    await screen.findByText("Read from the program.");
    click("Next");
    click("Add App");
    await waitFor(() => expect(page()).toHaveValue("https://github.com/studio/ClipCutter"));
    click("Cancel");
    expect((await api.snapshot()).suggestions).toEqual(["studio/ClipCutter", "someone/Notebook"]);
    click("Dismiss Selected");
    await waitFor(() => expect(screen.queryByText("studio/ClipCutter")).not.toBeInTheDocument());
    click("Dismiss someone/Notebook");
    await waitFor(() => expect(screen.queryByText("Pending")).not.toBeInTheDocument());
  });

  it("collapses Pending and dismisses all suggestions with monitoring off", async () => {
    await open("?empty&pending");
    const heading = await screen.findByRole("button", { name: /Pending/ });
    fireEvent.click(heading);
    await waitFor(() => expect(heading).toHaveAttribute("aria-expanded", "false"));
    fireEvent.click(heading);
    fireEvent.click(await screen.findByRole("button", { name: "Dismiss All" }));
    await waitFor(() => expect(heading).not.toBeInTheDocument());
  });

  it("adds an app in three steps, protecting what looks like data", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Add App…" }));
    const progress = within(screen.getByRole("list", { name: "Progress Steps" }));
    expect(progress.getAllByRole("listitem")).toHaveLength(3);
    expect(progress.getByRole("listitem", { current: "step" })).toHaveTextContent("App");
    fireEvent.change(screen.getByRole("textbox", { name: "GitHub Page" }), { target: { value: "https://github.com/examplestudio/example" } });
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Detect" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
    expect(await screen.findByText("Read from the program.")).toBeInTheDocument();
    expect(progress.getByRole("listitem", { current: "step" })).toHaveTextContent("Location");
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(progress.getByRole("listitem", { current: "step" })).toHaveTextContent("Protection");
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(progress.getByRole("listitem", { current: "step" })).toHaveTextContent("Location");
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("button", { name: "Stop Protecting db" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add File…" }));
    expect(await screen.findByRole("button", { name: "Stop Protecting settings.ini" })).toBeInTheDocument();
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Add App" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByText("examplestudio/example")).toBeInTheDocument();
  });

  it("adds only the chosen executable from its own folder", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Find Apps in a Folder…" }));
    fireEvent.click(screen.getByRole("button", { name: "Choose EXE…" }));
    expect(await screen.findByText("1 of 1 ticked", {}, { timeout: 3000 })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add 1 App" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const { api } = await import("./api");
    expect((await api.snapshot()).apps).toMatchObject([{ folder: "D:\\Apps\\Example", program: "example.exe", installed: "v699" }]);
  });

  it("finds the apps in a folder, and adds the ticked ones", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Find Apps in a Folder…" }));
    fireEvent.click(screen.getByRole("button", { name: "Choose Folder…" }));
    const box = (name: string) => screen.findByRole("checkbox", { name });
    // The sure ones are looked up by themselves, one after the other.
    await waitFor(async () => expect(await box("Example")).toBeChecked(), { timeout: 3000 });
    await waitFor(async () => expect(await box("Lantern")).toBeChecked(), { timeout: 3000 });
    expect(await box("Block Launcher")).not.toBeChecked();
    expect(await box("ClipCutter")).toBeDisabled();
    fireEvent.click(await box("Example"));
    fireEvent.click(screen.getByRole("button", { name: "Select None" }));
    expect(await box("Lantern")).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Select All" }));
    expect(await box("Example")).toBeChecked();
    expect(await box("Lantern")).toBeChecked();
    expect(await box("Block Launcher")).not.toBeChecked();
    expect(await box("ClipCutter")).toBeDisabled();
    // A doubtful one only once it's ticked.
    fireEvent.click(await box("Block Launcher"));
    await waitFor(async () => expect(await box("block-launcher")).toBeChecked(), { timeout: 3000 });
    // One without a page has to be searched for.
    fireEvent.click(screen.getAllByRole("button", { name: "Search GitHub" })[0]);
    fireEvent.click(await screen.findByRole("button", { name: /maker.clipcutter/ }));
    await waitFor(async () => expect(await box("clipcutter")).toBeChecked(), { timeout: 3000 });
    fireEvent.click(await box("Lantern"));
    fireEvent.click(screen.getByRole("button", { name: "Add 3 Apps" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const { api } = await import("./api");
    expect((await api.snapshot()).apps.map((app) => app.repository)).toEqual(["examplestudio/example", "someone/block-launcher", "maker/clipcutter"]);
  });

  it("tells notes it couldn't get from notes that don't exist", async () => {
    await open("?view=list");
    const { api } = await import("./api");
    const notes = vi.spyOn(api, "notes").mockRejectedValueOnce("Couldn't reach GitHub.").mockResolvedValueOnce([]);
    fireEvent.click((await screen.findAllByRole("button", { name: "Release Notes", expanded: false }))[0]);
    const problem = await screen.findByText("Couldn't get the release notes. Couldn't reach GitHub.");
    fireEvent.click(within(problem.parentElement!).getByRole("button", { name: "Try Again" }));
    expect(await screen.findByText(/isn't among this app's latest releases/)).toBeInTheDocument();
    expect(notes).toHaveBeenCalledTimes(2);
  });

  it("keeps the window's transparency for each theme", async () => {
    await open("?mica");
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    const slider = await screen.findByRole("slider", { name: "Transparency Strength" });
    expect(slider).toHaveValue("80");
    fireEvent.change(slider, { target: { value: "35" } });
    await waitFor(() => expect(document.documentElement.style.getPropertyValue("--fui-backdrop-strength")).toBe("0.35"));
    // The choice saved before each theme had its own went to both.
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() => expect(screen.getByRole("slider")).toHaveValue("80"));
    fireEvent.click(screen.getByRole("radio", { name: "Off" }));
    await waitFor(() => expect(screen.queryByRole("slider")).not.toBeInTheDocument());
    fireEvent.click(screen.getByRole("radio", { name: "Dark" }));
    await waitFor(() => expect(screen.getByRole("slider")).toHaveValue("35"));
  });

  it("installs an app for you, into its own folder", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Add App…" }));
    fireEvent.change(screen.getByRole("textbox", { name: "GitHub Page" }), { target: { value: "https://github.com/examplestudio/example" } });
    fireEvent.click(screen.getByRole("button", { name: "Detect" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByText("Install It for Me"));
    const progress = within(screen.getByRole("list", { name: "Progress Steps" }));
    expect(progress.getAllByRole("listitem")).toHaveLength(2);
    expect(progress.getByRole("listitem", { current: "step" })).toHaveTextContent("Install To");
    fireEvent.click(screen.getByText("Already Installed"));
    expect(progress.getAllByRole("listitem")).toHaveLength(3);
    fireEvent.click(screen.getByText("Install It for Me"));
    expect(screen.getByRole("button", { name: "Install App" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Install To" })).toHaveValue("D:\\Apps\\Example"));
    fireEvent.click(screen.getByRole("button", { name: "Install App" }));
    fireEvent.click(await screen.findByRole("button", { name: "Continue" }, { timeout: 3000 }));
    expect(await screen.findByRole("dialog", { name: "Example Is Installed" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open App" })).toBeInTheDocument();
  });

  it("edits the pattern by clicking parts, typing, and avoiding words", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Add App…" }));
    fireEvent.change(screen.getByRole("textbox", { name: "GitHub Page" }), { target: { value: "https://github.com/examplestudio/example" } });
    fireEvent.click(screen.getByRole("button", { name: "Detect" }));
    fireEvent.click(await screen.findByRole("button", { name: "Edit Pattern" }));
    expect(screen.getByRole("button", { name: "700", pressed: true })).toBeInTheDocument();
    const next = screen.getByRole("button", { name: "Next" });
    fireEvent.click(screen.getByRole("button", { name: "700" }));
    fireEvent.click(screen.getByRole("button", { name: "only" }));
    expect(await screen.findByText("Also Fits")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("switch", { name: "Advanced" }));
    const field = screen.getByRole("textbox", { name: "Pattern" });
    expect(field).toHaveValue("Example.Studio.700.-.Windows.-.Extract.*.zip");
    fireEvent.change(field, { target: { value: "example*debug.zip" } });
    await waitFor(() => expect(next).toBeEnabled());
    fireEvent.change(screen.getByRole("textbox", { name: "Words to Avoid" }), { target: { value: "arm64, debug" } });
    expect(await screen.findByText("No file matches, so there would be nothing to download.")).toBeInTheDocument();
    expect(next).toBeDisabled();
  });

  it("closes with Escape even when nothing in the dialog has the focus", async () => {
    await open("?empty");
    fireEvent.click(await screen.findByRole("button", { name: "Add App…" }));
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("groups the library by what each app needs, and remembers what is collapsed", async () => {
    await open();
    const headings = () => screen.getAllByRole("button", { expanded: true }).map((button) => button.textContent);
    await screen.findByText("Example Studio");
    expect(headings()).toEqual(["Needs You3", "Updates Available2", "Up to Date2"]);
    fireEvent.click(screen.getByRole("button", { name: /Up to Date/ }));
    await waitFor(() => expect(screen.queryByText("Ditto")).not.toBeInTheDocument());
    const { api } = await import("./api");
    expect((await api.snapshot()).settings.collapsedGroups).toEqual(["current"]);
  });

  it("launches an app with a double click, but not from its buttons or while it's busy", async () => {
    await open("?view=tiles");
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const { api } = await import("./api");
    const launch = vi.spyOn(api, "openApp").mockResolvedValue();
    const tile = (name: RegExp) => screen.getByRole("button", { name });
    for (const name of [/^ImageGlass/, /^A Program with a Very Long Name/]) {
      const box = tile(name).closest<HTMLElement>(".tile")!;
      const notes = within(box).getByRole("button", { name: "Release Notes" });
      notes.focus();
      expect(notes).toHaveFocus();
      fireEvent.click(notes);
      fireEvent.keyDown(await screen.findByRole("dialog", { name }), { key: "Escape" });
    }
    fireEvent.click(tile(/^ImageGlass/), { detail: 1 });
    expect(launch).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.doubleClick(tile(/^ImageGlass/));
    fireEvent.click(tile(/^Ditto/), { detail: 0 });
    fireEvent.doubleClick(tile(/^ShareX/));
    expect(launch.mock.calls).toEqual([["imageglass"], ["ditto"]]);
    fireEvent.click(tile(/^OBS Studio/), { detail: 1 });
    expect(await screen.findByRole("dialog", { name: "OBS Studio" })).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });

    launch.mockClear();
    for (const [view, area] of [["Cards", ".card"], ["List", ".row-main"]]) {
      fireEvent.click(screen.getByRole("radio", { name: view }));
      const name = await screen.findByText("ImageGlass", { selector: `${area} .name b` });
      const box = name.closest<HTMLElement>(area!)!;
      fireEvent.doubleClick(within(box).getByRole("button", { name: "More Actions" }));
      fireEvent.doubleClick(name);
    }
    expect(launch).toHaveBeenCalledTimes(2);
  });

  it("sorts by author, in groups of their own, and remembers it", async () => {
    await open();
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    fireEvent.click(await screen.findByRole("combobox", { name: "Sort By" }));
    fireEvent.click(await screen.findByRole("option", { name: "Author" }));
    expect(await screen.findByRole("heading", { name: "examplestudio" })).toBeInTheDocument();
    const { api } = await import("./api");
    expect((await api.snapshot()).settings.sort).toBe("author");
  });

  it("changes an app's icon, offering only what there is", async () => {
    await open();
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    fireEvent.contextMenu((await screen.findByText("ImageGlass")).closest(".card")!);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Change Icon…" }));
    const dialog = await screen.findByRole("dialog", { name: "Change Icon" });
    expect(within(dialog).getByRole("radio", { name: /Automatic/ })).toBeChecked();
    expect(within(dialog).getByRole("radio", { name: /This folder has no icon/ })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("radio", { name: /Your Picture/ }));
    await waitFor(() => expect(within(dialog).getByRole("radio", { name: /Your Picture/ })).toBeChecked());
    fireEvent.click(within(dialog).getByRole("radio", { name: /Program's Icon/ }));
    await waitFor(() => expect(within(dialog).queryByRole("button", { name: "Choose Another Picture…" })).not.toBeInTheDocument());
  });

  it("lists past updates, of every app or of one", async () => {
    await open("?view=cards");
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    fireEvent.click(await screen.findByRole("button", { name: "Update History" }));
    expect(await screen.findByText("6 entries")).toBeInTheDocument();
    expect(screen.getByText("A Removed App")).toBeInTheDocument();
    expect(screen.getByText(/connection to GitHub was lost/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Library" }));
    fireEvent.contextMenu((await screen.findByText("ImageGlass")).closest(".card")!);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Update History" }));
    expect(await screen.findByText("1 entry")).toBeInTheDocument();
  });

  it("keeps a post-update command off until configured and sends each argument separately", async () => {
    await open();
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    fireEvent.contextMenu((await screen.findByText("ImageGlass")).closest(".card")!);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Edit…" }));
    expect(screen.queryByLabelText("Post-Update Program")).not.toBeInTheDocument();
    fireEvent.click(screen.getByLabelText("Run a Post-Update Command"));
    const save = screen.getByRole("button", { name: "Save Changes" });
    expect(save).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Choose EXE…" }));
    await waitFor(() => expect(save).toBeEnabled());
    const timeout = screen.getByLabelText("Timeout in Seconds");
    expect(timeout).toHaveValue(60);
    fireEvent.change(timeout, { target: { value: "301" } });
    expect(save).toBeDisabled();
    fireEvent.change(timeout, { target: { value: "300" } });
    const args = ["a path with spaces", "apply-hook"];
    args.forEach((value, index) => {
      fireEvent.click(screen.getByRole("button", { name: "Add Argument" }));
      fireEvent.change(screen.getByLabelText(`Argument ${index + 1}`), { target: { value } });
    });
    fireEvent.click(save);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const { api } = await import("./api");
    const app = (await api.snapshot()).apps.find((app) => app.name === "ImageGlass");
    expect(app?.postUpdate).toMatchObject({ arguments: args, timeoutSeconds: 300, directory: null });
  });

  it("opens the review by itself, and only once", async () => {
    await open();
    const dialog = await screen.findByRole("dialog", { name: "Review First Update" });
    expect(within(dialog).getByText("Is Your Data in Here?")).toBeInTheDocument();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Review…" })).toBeInTheDocument();
  });
});
