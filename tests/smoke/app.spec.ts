import { expect, test, type Locator, type Page } from "@playwright/test";

function collapsibleSection(page: Page, title: string): Locator {
  return page.locator("details.collapsible").filter({
    has: page.locator("summary", { hasText: title }),
  });
}

async function ensureSectionOpen(page: Page, title: string): Promise<Locator> {
  const section = collapsibleSection(page, title);
  if (!(await section.evaluate((node) => (node as HTMLDetailsElement).open))) {
    await section.locator("summary").click();
  }
  return section;
}

async function gotoApp(page: Page) {
  await page.goto("/");
  await expect(page.locator(".header-brand")).toHaveText("CM");
  await expect(page.getByRole("button", { name: "Minimize" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Maximize" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Close" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Windows", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByLabel("Accounts")).toBeVisible();
  await expect(page.locator(".detail-title")).toHaveText("Pro Workspace");
  await expect(page.locator(".detail-subtitle")).toContainText("acct-pro-001");
  await expect(page.locator(".detail-subtitle")).toContainText("ws-pro");
}

async function expectFlash(page: Page, message: string) {
  await expect(page.locator(".status-toast")).toContainText(message);
}

async function selectRuntime(page: Page, runtime: "Windows" | "WSL" | "Desktop") {
  await page.getByRole("button", { name: runtime, exact: true }).click();
  await expect(page.getByRole("button", { name: runtime, exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
}

async function selectSidebarProfile(page: Page, profileName: string) {
  await page
    .getByLabel("Accounts")
    .getByRole("button", { name: new RegExp(profileName, "i") })
    .click();

  await expect(page.locator(".detail-title")).toHaveText(profileName);
}

async function addAccount(page: Page, workspaceId: string, runtime: "Windows" | "WSL" | "Desktop") {
  const addAccountPanel = page.locator(".sidebar-add");
  await addAccountPanel.getByRole("textbox").fill(workspaceId);
  await addAccountPanel
    .getByRole("button", { name: new RegExp(`Add account in ${runtime}`, "i") })
    .click();
}

test.describe("desktop shell smoke", () => {
  test("loads the shell and shows the default selected account", async ({ page }) => {
    await gotoApp(page);

    await expect(page.locator(".detail-status")).toHaveText("Available");
    await expect(collapsibleSection(page, "Limits")).toContainText("300m window");
    await expect(collapsibleSection(page, "Account")).toContainText("External matches");
    await expect(collapsibleSection(page, "Activity")).toContainText(
      "Applied Pro Workspace to the shared Windows external Codex home.",
    );
  });

  test("preserves per-runtime profile selection while switching runtime context", async ({
    page,
  }) => {
    await gotoApp(page);

    await selectSidebarProfile(page, "Team Workspace");
    await expect(page.locator(".detail-status")).toHaveText("Limited");

    await selectRuntime(page, "WSL");
    await expect(page.locator(".detail-title")).toHaveText("Pro Workspace");

    await selectRuntime(page, "Windows");
    await expect(page.locator(".detail-title")).toHaveText("Team Workspace");
  });

  test("creates a workspace-bound account and resolves it from pending to ready", async ({
    page,
  }) => {
    await gotoApp(page);

    const addAccountPanel = page.locator(".sidebar-add");
    await addAccount(page, "ws-new", "Windows");

    await expectFlash(page, "Created a pending profile and started ChatGPT login.");
    await expect(page.locator(".detail-title")).toHaveText("Pending account");
    await expect(addAccountPanel.getByRole("textbox")).toHaveValue("");
    await expect(page.locator(".login-prompt")).toContainText(
      "Complete the ChatGPT login flow for Windows",
    );

    await page.getByRole("button", { name: "Refresh auth", exact: true }).click();
    await expectFlash(page, "Refreshed auth status.");

    await expect(page.locator(".detail-title")).toHaveText("ws-new");
    await expect(page.locator(".detail-subtitle")).toContainText("acct-new-03");
    await expect(page.locator(".detail-subtitle")).toContainText("ws-new");
  });

  test("keeps login polling tied to the profile that started it", async ({ page }) => {
    await gotoApp(page);

    await addAccount(page, "ws-poll", "Windows");
    await expect(page.locator(".detail-title")).toHaveText("Pending account");

    await selectRuntime(page, "WSL");
    await expect(page.locator(".detail-title")).toHaveText("Pro Workspace");

    await selectRuntime(page, "Windows");
    await expect(page.locator(".detail-title")).toHaveText("ws-poll", { timeout: 7000 });
    await expect(page.locator(".detail-subtitle")).toContainText("acct-new-03");
    await expect(page.locator(".detail-subtitle")).toContainText("ws-poll");
  });

  test("keeps polling earlier pending logins after a second login starts", async ({ page }) => {
    await gotoApp(page);

    await selectSidebarProfile(page, "Pending account");
    await page.getByRole("button", { name: "Continue login in Windows", exact: true }).click();
    await expectFlash(page, "Started the login flow.");

    await addAccount(page, "ws-second", "Windows");
    await expect(page.locator(".detail-title")).toHaveText("Pending account");

    await expect(page.locator(".detail-title")).toHaveText("ws-second", { timeout: 7000 });

    await expect(
      page.getByLabel("Accounts").getByRole("button", { name: /Account acct-new-03/i }),
    ).toBeVisible({ timeout: 7000 });
  });

  test("supports import existing homes and WSL distro detection from the environment panel", async ({
    page,
  }) => {
    await gotoApp(page);

    const windowsEnvironment = await ensureSectionOpen(page, "Environment");
    await windowsEnvironment.getByRole("button", { name: "Import existing" }).click();
    await expectFlash(page, "Imported existing homes.");

    await selectRuntime(page, "WSL");
    const wslEnvironment = await ensureSectionOpen(page, "Environment");
    await wslEnvironment.getByRole("button", { name: "Detect distros" }).click();
    await expectFlash(page, "Detected WSL distros.");
  });

  test("applies the selected profile to external runtime scopes", async ({ page }) => {
    await gotoApp(page);

    await selectSidebarProfile(page, "Team Workspace");
    const externalRuntimes = await ensureSectionOpen(page, "External runtimes");
    await externalRuntimes.getByRole("button", { name: "Apply Team Workspace" }).first().click();

    await expectFlash(
      page,
      "Applied the selected profile to the external Codex runtime scope.",
    );
    await expect(externalRuntimes).toContainText("Team Workspace (selected)");
  });
});
