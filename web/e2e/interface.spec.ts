import { expect, test, type Page } from "@playwright/test";

import { settle } from "./helpers";

async function fitsViewport(page: Page) {
  const overflow = await page.evaluate(() =>
    document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(overflow).toBeLessThanOrEqual(1);
}

test("the selected theme survives a reload and the mobile menu navigates", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.getByRole("button", { name: "Toggle color theme" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await fitsViewport(page);
  const menu = page.getByRole("button", { name: "Main menu" });
  const navigation = page.getByRole("navigation", { name: "Main navigation" });
  await menu.click();
  await expect(navigation).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(navigation).toBeHidden();
  await expect(menu).toBeFocused();
  await menu.click();
  await navigation.getByRole("link", { name: "Blocks" }).click();
  await expect(page).toHaveURL(/\/blocks$/);
  await expect(navigation).toBeHidden();
  await fitsViewport(page);
});

test("search shortcut and category preserve the backend's entity type", async ({ page }) => {
  await page.goto("/");
  test.skip((await settle(page)) !== "data", "Needs an indexed block");
  const block = page.locator(".activity-blocks tbody td:first-child a").first();
  if (!(await block.count())) test.skip(true, "No blocks yet");
  const href = await block.getAttribute("href");
  const height = await block.innerText();
  await page.keyboard.press("/");
  const input = page.getByRole("searchbox");
  await expect(input).toBeFocused();
  await input.fill("#" + height);
  await page.getByRole("combobox").selectOption("transaction");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await expect(page.getByTestId("search-empty")).toBeVisible();
  await expect(page.getByRole("combobox")).toHaveValue("transaction");
  await page.getByRole("link", { name: "Search all categories" }).click();
  await expect(page).toHaveURL(new URL(href!, page.url()).href);
  await expect(page.getByTestId("block-title")).toContainText(height);
});

test("live updates can be paused and resumed without losing the tables", async ({ page }) => {
  await page.goto("/");
  test.skip((await settle(page)) !== "data", "Needs an indexed chain");
  const live = page.getByTestId("live-head");
  await expect(live).toContainText("live stream");
  await live.getByRole("button", { name: "Pause updates" }).click();
  await expect(live).toContainText("Paused");
  await expect(page.locator(".dashboard-activity table").first()).toBeVisible();
  await live.getByRole("button", { name: "Resume updates" }).click();
  await expect(live).toContainText("live stream");
});

test("activity panels and transaction details fit narrow screens", async ({ page }) => {
  await page.goto("/");
  test.skip((await settle(page)) !== "data", "Needs an indexed chain");
  for (const width of [1440, 1024, 768, 390, 360]) {
    await page.setViewportSize({ width, height: 820 });
    await fitsViewport(page);
    const sizes = await page.locator(".activity-table .table-scroll").evaluateAll((els) =>
      els.map((el) => el.scrollWidth - el.clientWidth),
    );
    expect(sizes.every((overflow) => overflow <= 1)).toBeTruthy();
  }
  const tx = page.locator(".activity-txs a[href^='/txs/']").first();
  if (!(await tx.count())) test.skip(true, "No transactions yet");
  await tx.click();
  await expect(page.getByTestId("tx-title")).toHaveText("Transaction");
  await fitsViewport(page);
  const tabs = page.getByRole("navigation", { name: "Transaction sections" });
  await tabs.getByRole("link", { name: /Internal calls/ }).click();
  const calls = page.getByRole("region", { name: "Internal calls", exact: true });
  await expect(calls).toBeVisible();
  await fitsViewport(page);
  const first = calls.locator("details").first();
  if (await first.count()) {
    await expect(first.getByText("Output", { exact: true })).toBeVisible();
    await first.locator("summary").click();
    await expect(first.getByText("Output", { exact: true })).toBeHidden();
  }
});
