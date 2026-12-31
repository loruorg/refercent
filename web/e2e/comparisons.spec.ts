import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { buyerGuide, comparisons, otherOptions, services, vendors } from '../src/facts/competitors';

test.use({ javaScriptEnabled: false });

async function checkGuide(page: Page, path: string, guide: typeof buyerGuide) {
  await expect(page).toHaveURL((url) => url.pathname === path);
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  await expect(heading).toHaveCount(1);
  await expect(heading).toHaveText(guide.title);
  const canonical = await page.locator('link[rel="canonical"]').getAttribute('href');
  expect(new URL(canonical ?? '').pathname).toBe(path);
  await expect(page.locator('meta[name="description"]')).toHaveAttribute(
    'content',
    guide.description,
  );
  await expect(main.getByRole('table').getByRole('row')).toHaveCount(guide.rows.length + 1);
  for (const id of guide.sources) {
    await expect(main.locator(`a[href="${services[id].url}"]`)).toBeVisible();
  }
  for (const [question, answer] of guide.questions) {
    await expect(main.getByRole('heading', { name: question, exact: true })).toBeVisible();
    await expect(main.getByText(answer, { exact: true })).toBeVisible();
  }
  const schema = await page.locator('body script[type="application/ld+json"]').textContent();
  expect(JSON.parse(schema ?? '{}')).toMatchObject({
    '@graph': [
      { '@type': 'Article', headline: guide.title, url: canonical },
      {
        '@type': 'FAQPage',
        mainEntity: guide.questions.map(([name, text]) => ({
          '@type': 'Question',
          name,
          acceptedAnswer: { '@type': 'Answer', text },
        })),
      },
    ],
  });
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme });
      const overflow = await main.evaluate(
        (element) =>
          document.documentElement.scrollWidth > window.innerWidth ||
          [...element.querySelectorAll('th,td')].some(
            (cell) => cell.scrollWidth > cell.clientWidth + 1,
          ),
      );
      expect(overflow, `${path} at ${width}px in ${colorScheme} mode`).toBe(false);
    }
  }
}

test('The buying guide works without JavaScript', async ({ page }) => {
  await page.goto('/best-affiliate-software');
  await checkGuide(page, '/best-affiliate-software', buyerGuide);
  for (const vendor of vendors) {
    await expect(page.locator(`main a[href="/alternatives/${vendor}"]`)).toBeVisible();
  }
});

for (const vendor of vendors) {
  test(`${services[vendor].name} comparison and alternatives`, async ({ page }) => {
    await page.goto('/best-affiliate-software');
    await page.locator(`main a[href="/vs/${vendor}"]`).click();
    await checkGuide(page, `/vs/${vendor}`, comparisons[vendor]);
    await page.locator(`main a[href="/alternatives/${vendor}"]`).click();
    await checkGuide(page, `/alternatives/${vendor}`, otherOptions[vendor]);
    await page.getByRole('link', { name: 'Compare all five services' }).click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText(buyerGuide.title);
  });
}
