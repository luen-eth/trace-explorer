import { expect, test } from "@playwright/test";

import { expectNoPlaceholders, headerCells, settle } from "./helpers";

test.describe("pages and states", () => {
  test("an unindexed block shows the not-indexed state, not fake data", async ({ page }) => {
    await page.goto("/blocks/999999999999999999");
    const state = await settle(page);

    expect(["not-indexed", "error"]).toContain(state);
    if (state === "not-indexed") {
      await expect(page.getByTestId("not-indexed")).toContainText("Not indexed yet");
    }
    await expect(page.locator("table.data-table")).toHaveCount(0);
    await expectNoPlaceholders(page);
  });

  test("status page lists capabilities and coverage", async ({ page }) => {
    await page.goto("/status");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Indexer status");

    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    await expect(page.getByTestId("status-capabilities")).toBeVisible();
    await expect(page.getByTestId("status-capabilities")).toContainText("Node capabilities");
    await expect(page.getByTestId("status-coverage")).toContainText("Coverage per data kind");

    const headers = headerCells(page);
    await expect(headers).toContainText(["Method"]);
    await expect(headers).toContainText(["Status"]);
  });

  test("log search requires a filter and keeps filters in the URL", async ({ page }) => {
    await page.goto("/logs");
    await expect(page.getByRole("form", { name: "Log search" })).toBeVisible();
    await expect(page.getByTestId("logs-no-filters")).toContainText("No filters yet");

    const form = page.getByRole("form", { name: "Log search" });
    await form.getByRole("textbox", { name: "Address" }).fill("0x1111111111111111111111111111111111111111");
    await form.getByRole("button", { name: "Search logs" }).click();

    await expect(page).toHaveURL(/address=0x1111111111111111111111111111111111111111/);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Event logs");
    await expectNoPlaceholders(page);
  });

  test("contract tabs are links, so the tab survives a reload", async ({ page }) => {
    await page.goto("/contracts");
    const tabs = page.getByRole("navigation", { name: "Contract lists" });
    await expect(tabs.getByRole("link", { name: "Recent" })).toHaveAttribute("aria-current", "page");

    await tabs.getByRole("link", { name: "Verified" }).click();
    await expect(page).toHaveURL(/tab=verified/);
    await expect(page.getByRole("navigation", { name: "Contract lists" }).getByRole("link", { name: "Verified" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  test("address tabs are links with a ?tab= query", async ({ page }) => {
    await page.goto("/address/0x1111111111111111111111111111111111111111");
    await expect(page.getByRole("heading", { level: 1 })).toContainText("Address");

    // The tab strip renders independently of the tab rows, so it is asserted here.
    const tabs = page.getByRole("navigation", { name: "Address activity sections" });
    await expect(tabs).toBeVisible();
    await tabs.getByRole("link", { name: /Token transfers/ }).click();
    await expect(page).toHaveURL(/tab=token-transfers/);
    await expect(page.getByTestId("page-title")).toContainText("Address");
  });

  test("transaction tabs are links, and the State tab only appears when the node serves a diff", async ({ page }) => {
    await page.goto("/txs");
    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    const firstTx = page.locator("table.data-table a[href*='/txs/0x']").first();
    await firstTx.click();
    await expect(page.getByTestId("tx-title")).toBeVisible();

    const tabs = page.getByRole("navigation", { name: "Transaction sections" });
    await expect(tabs.getByRole("link", { name: "Overview" })).toHaveAttribute("aria-current", "page");

    // The State tab is conditional: present only when the node returned a diff.
    const stateTab = tabs.getByRole("link", { name: "State" });
    const stateCount = await stateTab.count();
    test.skip(stateCount === 0, "node does not serve a prestate diff on this stack");

    await stateTab.click();
    await expect(page).toHaveURL(/tab=state/);
    await expect(page.getByTestId("tx-state-diff")).toBeVisible();
    await expect(page.getByTestId("state-diff-unavailable")).toHaveCount(0);
  });

  test("backend error state offers a retry", async ({ page }) => {
    await page.goto("/");
    const state = await settle(page);
    if (state !== "error") {
      test.skip(true, "backend reachable, nothing to retry");
    }
    const error = page.getByTestId("dashboard-error");
    await expect(error.getByRole("button", { name: "Retry" })).toBeVisible();
    await expect(error).toContainText("no placeholder figures");
  });

  test("unknown route renders the not-found boundary", async ({ page }) => {
    const response = await page.goto("/this-route-does-not-exist");
    expect(response?.status()).toBe(404);
    await expect(page.getByTestId("not-found")).toBeVisible();
    await expect(page.getByTestId("not-found")).toContainText("Page not found");
  });
});
