import { expect, test, type Locator, type Page } from "@playwright/test";

function workspaceBlock(page: Page, heading: string): Locator {
  return page.locator("section.workspace-block").filter({
    has: page.getByRole("heading", { name: heading, exact: true }),
  });
}

function runtimeCard(page: Page, label: string): Locator {
  return page.locator(".external-runtime-card").filter({
    has: page.getByRole("heading", { name: label, exact: true }),
  });
}

async function gotoApp(page: Page) {
  await page.goto("/");
  await expect(page.getByLabel("Runtime rail")).toBeVisible();
  await expect(
    page.locator("main").getByRole("heading", { name: "Windows", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Windows · Pro Workspace")).toBeVisible();
}

async function expectFlash(page: Page, message: string) {
  await expect(page.locator(".status-strip")).toContainText(message);
}

async function selectRuntime(page: Page, runtime: "Windows" | "WSL" | "Desktop") {
  await page.getByRole("button", { name: runtime, exact: true }).click();
  await expect(
    page.locator("main").getByRole("heading", { name: runtime, exact: true }),
  ).toBeVisible();
}

async function selectSidebarProfile(page: Page, profileName: string) {
  await page
    .getByLabel("Runtime profiles")
    .getByRole("button", { name: new RegExp(profileName, "i") })
    .click();

  await expect(
    page.locator("main").getByRole("heading", { name: profileName, exact: true }),
  ).toBeVisible();
}

test.describe("desktop shell smoke", () => {
  test("loads the shell and replaces launch controls with external runtime inventory", async ({
    page,
  }) => {
    await gotoApp(page);

    await expect(page.locator("main").getByRole("heading", { name: "Pro Workspace" })).toBeVisible();
    await expect(page.locator("main").getByRole("heading", { name: "Limits" })).toBeVisible();
    await expect(page.locator("main").getByRole("heading", { name: "Account" })).toBeVisible();
    await expect(
      page.locator("main").getByRole("heading", { name: "External runtimes" }),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: /Start Windows CLI/i })).toHaveCount(0);

    const windowsCard = runtimeCard(page, "Windows CLI");
    await expect(windowsCard).toContainText("C:\\Users\\danal\\.codex");
    await expect(windowsCard).toContainText("Pro Workspace");
    await expect(windowsCard).toContainText("Desktop app");

    await page.getByRole("button", { name: "Collapse runtime panel" }).click();
    await expect(page.locator(".shell-panel")).toHaveClass(/closed/);

    await page.getByRole("button", { name: "Open runtime panel" }).click();
    await expect(page.locator(".shell-panel")).toHaveClass(/open/);
    await expect(page.getByLabel("Runtime profiles")).toBeVisible();
  });

  test("preserves per-runtime profile selection while switching runtime context", async ({
    page,
  }) => {
    await gotoApp(page);

    await selectSidebarProfile(page, "Team Workspace");
    await expect(page.getByText("Windows · Team Workspace")).toBeVisible();
    await expect(page.locator(".workspace-status .status-tag")).toHaveText("Limited");
    await expect(workspaceBlock(page, "Limits")).toContainText("100%");

    await selectRuntime(page, "WSL");
    await expect(page.getByText("WSL · Pro Workspace")).toBeVisible();
    await expect(runtimeCard(page, "WSL · Ubuntu-24.04")).toContainText("/home/danal/.codex");

    await selectRuntime(page, "Windows");
    await expect(page.getByText("Windows · Team Workspace")).toBeVisible();
    await expect(page.locator("main").getByRole("heading", { name: "Team Workspace" })).toBeVisible();
  });

  test("adds an account and resolves it from pending login to a ready profile", async ({
    page,
  }) => {
    await gotoApp(page);

    const addAccountPanel = page.locator(".panel-group").filter({
      has: page.getByText("Add account", { exact: true }),
    });

    await addAccountPanel.getByRole("textbox").fill("ws-new");
    await addAccountPanel.getByRole("button", { name: /Add account in Windows/i }).click();

    await expectFlash(page, "Created a pending profile and started ChatGPT login.");
    await expect(page.locator("main").getByRole("heading", { name: "Pending account" })).toBeVisible();
    await expect(addAccountPanel.getByRole("textbox")).toHaveValue("");

    const loginRequiredSection = workspaceBlock(page, "Login required");
    await expect(loginRequiredSection).toContainText("enable external runtime control");

    await loginRequiredSection
      .getByRole("button", { name: /Continue login in Windows/i })
      .click();
    await expectFlash(page, "Started the login flow.");

    await loginRequiredSection.getByRole("button", { name: "Sync homes" }).click();
    await expectFlash(page, "Synced homes.");

    await page.getByText("Details", { exact: true }).click();
    const detailsGrid = loginRequiredSection.locator(".details-content .detail-grid");
    await expect(detailsGrid.getByText("Store", { exact: true })).toBeVisible();
    await expect(detailsGrid.getByText("Home", { exact: true })).toBeVisible();

    await loginRequiredSection.getByRole("button", { name: "Refresh auth" }).click();
    await expectFlash(page, "Refreshed auth status.");

    await expect(page.locator("main").getByRole("heading", { name: "ws-new" })).toBeVisible();
    await expect(page.locator("main")).toContainText("acct-new-03");
    await expect(
      page.locator("main").getByRole("heading", { name: "External runtimes" }),
    ).toBeVisible();
  });

  test("supports import existing homes and WSL distro detection from the runtime overview", async ({
    page,
  }) => {
    await gotoApp(page);

    await page.getByRole("button", { name: "Import existing homes" }).click();
    await expectFlash(page, "Imported existing homes.");

    await selectRuntime(page, "WSL");
    await expect(page.getByRole("button", { name: "Detect distros" })).toBeVisible();
    await page.getByRole("button", { name: "Detect distros" }).click();
    await expectFlash(page, "Detected WSL distros.");

    await selectRuntime(page, "Desktop");
    await expect(runtimeCard(page, "Desktop app")).toContainText("C:\\Users\\danal\\.codex");
    await expect(page.getByRole("button", { name: "Detect distros" })).toHaveCount(0);
  });

  test("refreshes profile data and applies the selected profile to external runtime scopes", async ({
    page,
  }) => {
    await gotoApp(page);

    const limitsSection = workspaceBlock(page, "Limits");
    await limitsSection.getByRole("button", { name: "Refresh" }).click();
    await expectFlash(page, "Loaded rate limits.");

    const accountSection = workspaceBlock(page, "Account");
    await accountSection.getByRole("button", { name: "Refresh auth" }).click();
    await expectFlash(page, "Refreshed auth status.");

    await accountSection.getByRole("button", { name: "Sync homes" }).click();
    await expectFlash(page, "Synced homes.");

    await selectSidebarProfile(page, "Team Workspace");
    await accountSection.getByRole("button", { name: "Set default" }).click();
    await expectFlash(page, "Updated active profile.");
    await expect(accountSection).toContainText("Already default");

    await runtimeCard(page, "Windows CLI")
      .getByRole("button", { name: "Apply selected profile" })
      .click();
    await expectFlash(
      page,
      "Applied the selected profile to the external Codex runtime scope.",
    );
    await expect(runtimeCard(page, "Windows CLI")).toContainText("Team Workspace");

    await selectRuntime(page, "Desktop");
    await expect(runtimeCard(page, "Desktop app")).toContainText("Team Workspace");

    await selectRuntime(page, "WSL");
    await selectSidebarProfile(page, "Team Workspace");
    await runtimeCard(page, "WSL · Ubuntu-24.04")
      .getByRole("button", { name: "Apply selected profile" })
      .click();
    await expectFlash(
      page,
      "Applied the selected profile to the external Codex runtime scope.",
    );
    await expect(runtimeCard(page, "WSL · Ubuntu-24.04")).toContainText("Team Workspace");
  });

  test("reveals activity history without showing the old manager-owned sessions panel", async ({
    page,
  }) => {
    await gotoApp(page);

    await page.getByText("More details", { exact: true }).click();
    await expect(page.getByRole("heading", { name: "Activity" })).toBeVisible();
    await expect(page.getByText("Applied Pro Workspace to the shared Windows external Codex home.")).toBeVisible();
    await expect(page.getByRole("heading", { name: "Sessions" })).toHaveCount(0);
  });

  test("shows the restricted login-only state for a profile without an account", async ({
    page,
  }) => {
    await gotoApp(page);

    await page
      .locator(".runtime-profile-picks")
      .getByRole("button", { name: "Pending account", exact: true })
      .click();
    await expect(page.locator("main").getByRole("heading", { name: "Pending account" })).toBeVisible();
    await expect(page.getByText("Login required for this profile.")).toBeVisible();
    await expect(page.locator("main").getByRole("heading", { name: "Limits", exact: true })).toHaveCount(0);
    await expect(page.locator("main").getByRole("heading", { name: "Account", exact: true })).toHaveCount(0);
    await expect(
      page.locator("main").getByRole("heading", { name: "External runtimes", exact: true }),
    ).toHaveCount(0);

    await page.getByRole("button", { name: /Continue login in Windows/i }).click();
    await expectFlash(page, "Started the login flow.");
  });
});
