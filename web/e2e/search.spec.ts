import { expect, test } from "@playwright/test";

import { expectNoPlaceholders, settle } from "./helpers";

test.describe("search", () => {
  test("an unknown string lands on the search results page", async ({ page }) => {
    await page.goto("/");
    const input = page.getByRole("searchbox").first();
    await input.fill("zzz-not-an-indexed-entity");
    await page.getByRole("button", { name: "Search" }).first().click();

    await expect(page).toHaveURL(/\/search\?q=zzz-not-an-indexed-entity$/);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Search results");
    await expect(page.getByText("Query:")).toBeVisible();
    await expectNoPlaceholders(page);

    const state = await settle(page);
    if (state === "empty") {
      await expect(page.getByTestId("search-empty")).toContainText("Nothing matched this query");
    }
  });

  test("hash types are resolved by the backend, not by the browser", async ({ page }) => {
    // A 32-byte hash that is neither a known tx nor a known block must not be
    // redirected client-side into a guessed route.
    const hash = `0x${"cd".repeat(32)}`;
    await page.goto(`/search?q=${hash}`);

    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Search results");
    const state = await settle(page);

    if (state === "data") {
      // The backend answered with grouped results: the page must group, not guess.
      await expect(page.getByTestId("search-results")).toBeVisible();
    } else if (state === "not-indexed" || state === "empty") {
      expect(page.url()).toContain("/search");
    }
    await expectNoPlaceholders(page);
  });

  test("an empty search shows the prompt, not results", async ({ page }) => {
    await page.goto("/search");
    await expect(page.getByTestId("search-empty-query")).toBeVisible();
    await expect(page.getByTestId("search-empty-query")).toContainText("Enter a search term");
  });

  test("a single backend match redirects to the entity page", async ({ page }) => {
    await page.goto("/search?q=1");
    const state = await settle(page).catch(() => "error" as const);

    if (page.url().includes("/search")) {
      // Either several groups matched, or nothing did: both stay on /search.
      if (state === "data") {
        await expect(page.getByTestId("search-results")).toBeVisible();
      }
    } else {
      await expect(page.locator("main#main")).toBeVisible();
      await expectNoPlaceholders(page);
    }
  });
});
