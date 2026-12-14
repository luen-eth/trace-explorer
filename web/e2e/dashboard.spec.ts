import { expect, test } from "@playwright/test";

import type { StatusResponse } from "../lib/types";
import { expectNoPlaceholders, headerCells, settle } from "./helpers";

test.describe("dashboard", () => {
  test("renders the chain identity served by the backend", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(/^(Ethereum|EVM) Explorer$/);

    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    const label = page.getByTestId("chain-label");
    await expect(label).toBeVisible();
    await expect(label).not.toHaveText("—");

    const chainId = page.getByTestId("chain-id");
    await expect(chainId).toBeVisible();
    await expect(chainId).toHaveText(/^[0-9][0-9,]*$/);

    const identity = page.getByTestId("chain-identity");
    await expect(identity).toContainText("Genesis hash");
    await expect(identity).toContainText("Client");
  });

  test("shows head, lag and measured totals without inventing numbers", async ({ page }) => {
    await page.goto("/");
    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    const head = page.getByTestId("live-head");
    await expect(head).toBeVisible();
    await expect(head).toContainText("Head block");
    await expect(head).toContainText("Indexed block");
    // An idle chain still needs to complete the SSE handshake before the first ping.
    await expect(head).toContainText("live stream", { timeout: 10_000 });

    const stats = page.getByTestId("network-stats");
    await expect(stats).toContainText("Measured totals");
    await expect(stats).toContainText("Blocks");

    await expectNoPlaceholders(page);
  });

  test("renders the chain id from the backend in the document title area", async ({ page }) => {
    await page.goto("/");
    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    const chainIdText = await page.getByTestId("chain-id").innerText();
    const digits = chainIdText.replace(/,/g, "");
    expect(Number.parseInt(digits, 10)).toBeGreaterThan(0);
  });

  test("counters match the API and estimates are labelled", async ({ page, request }) => {
    await page.goto("/");
    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    interface StatusPayload {
      chain?: { chain_id?: number };
      stats?: { blocks?: number; transactions?: number; is_estimate?: boolean };
    }

    const response = await request.get("/api/v1/status");
    expect(response.ok()).toBe(true);
    const payload = (await response.json()) as StatusPayload;

    const chainId = payload.chain?.chain_id;
    if (typeof chainId === "number") {
      await expect(page.getByTestId("chain-id")).toHaveText(chainId.toLocaleString("en-US"));
    }

    const counters = page.getByTestId("network-stats");
    const blocks = payload.stats?.blocks;
    if (typeof blocks === "number") {
      const card = counters.locator(".stat-card").filter({ hasText: /blocks/i }).first();
      await expect(card.locator(".stat-value")).toHaveText(blocks.toLocaleString("en-US"));
    }

    if (payload.stats?.is_estimate === true) {
      await expect(counters).toContainText("estimate");
    } else {
      await expect(counters).not.toContainText("estimate");
    }
  });

  test("groups node capability variants and links to full status on mobile", async ({ page, request }) => {
    await page.setViewportSize({ width: 360, height: 800 });
    await page.goto("/#capabilities");
    const state = await settle(page);
    test.skip(state !== "data", `backend not available here (state: ${state})`);

    const response = await request.get("/api/v1/status");
    expect(response.ok()).toBe(true);
    const { capabilities } = (await response.json()) as StatusResponse;
    const items = capabilities?.items ?? [];
    const sample = items.find((item) => item.status === "unknown" && item.variant)
      ?? items.find((item) => item.variant) ?? items[0];
    if (!capabilities || !sample?.method || !sample.status) return test.skip(true, "No capabilities probed");

    const panel = page.getByTestId("capabilities");
    await expect(panel.locator(".cap-row strong")).toHaveText(
      [capabilities.supported, capabilities.unsupported, capabilities.unknown].map(String),
    );
    await expect(panel).not.toContainText("RPC reachable: —");

    await expect(panel.getByRole("heading")).toBeInViewport();
    const group = panel.locator(`details[data-status="${sample.status}"]`);
    await group.locator("summary").click();
    const name = page.getByText(sample.method, { exact: true });
    const method = group.locator("code").and(name);
    await expect(method).toHaveCount(1);
    await expect(method).toBeVisible();
    const row = group.locator("li").filter({ has: name });
    for (const item of items) {
      if (item.method === sample.method && item.status === sample.status && item.variant) {
        await expect(row).toContainText(item.variant, { useInnerText: true });
      }
    }

    expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    await panel.getByRole("link", { name: "Full status" }).click();
    await expect(page).toHaveURL(/\/status#node-capabilities$/);
    await expect(page.getByTestId("status-capabilities").getByRole("heading")).toBeInViewport();
  });

  test("never prints undefined or NaN on any page", async ({ page }) => {
    const routes = ["/", "/blocks", "/txs", "/tokens", "/contracts", "/logs", "/status", "/search?q=0xdeadbeef"];

    for (const route of routes) {
      await page.goto(route);
      // Wait for the main landmark, then let Suspense resolve for a moment.
      await expect(page.locator("main#main")).toBeVisible();
      await page.waitForTimeout(1500);
      await expectNoPlaceholders(page);
    }
  });

  test("block list has real table headers and a working navigation", async ({ page }) => {
    await page.goto("/");
    await page.getByRole("navigation", { name: "Main navigation" }).getByRole("link", { name: "Blocks" }).click();

    await expect(page).toHaveURL(/\/blocks$/);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Blocks");

    const state = await settle(page);
    if (state === "data") {
      const headers = headerCells(page);
      await expect(headers.first()).toHaveText("Block");
      await expect(headers).toContainText(["Age"]);
      await expect(headers).toContainText(["Txs"]);
      await expect(page.getByRole("navigation", { name: "List pagination" })).toBeVisible();
    }

    await page.getByRole("navigation", { name: "Main navigation" }).getByRole("link", { name: "Overview" }).click();
    await expect(page).toHaveURL(/\/$/);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(/^(Ethereum|EVM) Explorer$/);
  });
});
