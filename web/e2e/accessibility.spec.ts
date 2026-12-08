import AxeBuilder from "@axe-core/playwright";
import { expect, test, type APIRequestContext } from "@playwright/test";

type Row = Record<string, unknown>;

async function firstRow(request: APIRequestContext, path: string): Promise<Row> {
  const response = await request.get(`/api/v1${path}`);
  expect(response.ok(), `${path} must be available`).toBe(true);
  const payload = await response.json() as { items?: Row[] };
  expect(payload.items?.length, `${path} must contain seeded records`).toBeGreaterThan(0);
  return payload.items![0]!;
}

function string(row: Row, field: string): string {
  expect(typeof row[field], `seeded ${field}`).toBe("string");
  expect(row[field]).toBeTruthy();
  return row[field] as string;
}

// Discovery happens through the same browser-facing proxy as the page under
// test. No hard-coded fixture address, unsupported-route skip, or mocked API.
test("principal populated pages have no serious or critical axe violations", async ({ page, request }, testInfo) => {
  const [block, tx, token, contract] = await Promise.all([
    firstRow(request, "/blocks?limit=1"), firstRow(request, "/transactions?limit=1"),
    firstRow(request, "/tokens?limit=1"), firstRow(request, "/contracts?limit=1"),
  ]);
  const address = string(tx, "from");
  const tokenAddress = string(token, "address");
  const contractAddress = string(contract, "address");
  const txHash = string(tx, "hash");
  const routes = ["/", "/blocks", "/txs", "/tokens", "/contracts", "/status", "/search",
    `/logs?address=${encodeURIComponent(tokenAddress)}`, `/blocks/${String(block.number)}`,
    `/txs/${txHash}`, `/address/${address}`, `/tokens/${tokenAddress}`, `/contracts/${contractAddress}`];

  // Include actual NFT collection/detail pages from the seeded token list.
  const tokens = await request.get("/api/v1/tokens?limit=100");
  expect(tokens.ok()).toBe(true);
  const items = (await tokens.json() as { items: Row[] }).items;
  let nftRoutes: string[] = [];
  for (const nft of items.filter((item) => item.standard === "erc721" || item.standard === "erc1155")) {
    const nftAddress = string(nft, "address");
    const collection = await request.get(`/api/v1/nft/${nftAddress}?limit=25`);
    expect(collection.ok()).toBe(true);
    const collectionBody = await collection.json() as { items?: Row[]; tokens?: Row[] };
    const nftItem = (collectionBody.items ?? collectionBody.tokens)?.find((item) => /^\d+$/.test(String(item.token_id ?? "")));
    if (nftItem) {
      nftRoutes = [`/nft/${nftAddress}`, `/nft/${nftAddress}/${String(nftItem.token_id)}`];
      break;
    }
  }
  expect(nftRoutes, "an actual seeded NFT collection and item are required").toHaveLength(2);
  routes.push(...nftRoutes);

  for (const route of routes) {
    await test.step(`${testInfo.project.name} ${route}`, async () => {
      const response = await page.goto(route);
      expect(response?.ok()).toBe(true);
      await expect(page.locator("main h1")).toBeVisible();
      await expect(page.locator(".skeleton")).toHaveCount(0);
      await expect(page.locator(".state-error, .state-indexed")).toHaveCount(0);
      // /search intentionally audits the empty-query form; other pages must
      // have their real records, not an unavailable or empty data state.
      if (route !== "/search") await expect(page.locator("main > .state-empty")).toHaveCount(0);
      expect(await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches))
        .toBe(testInfo.project.name === "dark");
      await page.evaluate(() => document.fonts.ready);
      const scan = await new AxeBuilder({ page }).analyze();
      const findings = scan.violations.map(({ id, impact, nodes }) => ({
        id, impact, targets: nodes.map((node) => node.target),
      }));
      await testInfo.attach(`axe-${testInfo.project.name}-${encodeURIComponent(route)}`, {
        body: JSON.stringify({ route, theme: testInfo.project.name, findings }, null, 2),
        contentType: "application/json",
      });
      expect(findings.filter((item) => item.impact === "serious" || item.impact === "critical"), route).toEqual([]);
    });
  }
});
