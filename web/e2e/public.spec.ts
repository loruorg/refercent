import { expect, test } from '@playwright/test';

test('Order amount and rate update the commission', async ({ page }) => {
  await page.goto('/');
  await page.locator('#sale').press('ArrowRight');
  await expect(page.locator('#commission')).toHaveText('$42.00');
  await page.locator('#rate').press('ArrowRight');
  await expect(page.locator('#commission')).toHaveText('$44.10');
  await expect(page.locator('#kept')).toHaveText('$165.90');
  await page.getByRole('link', { name: 'Connect your checkout' }).click();
  await expect(page).toHaveURL(/\/docs$/);
});

test('A drag on the coin sets the rate and does not jump past the top', async ({ page }) => {
  await page.goto('/');
  const box = (await page.locator('#coin').boundingBox())!;
  const center = [box.x + box.width / 2, box.y + box.height / 2];
  const at = (turn: number): [number, number] => {
    const angle = (turn - 0.25) * 2 * Math.PI;
    return [center[0] + 80 * Math.cos(angle), center[1] + 80 * Math.sin(angle)];
  };
  await page.mouse.move(...at(0.25));
  await page.mouse.down();
  await expect(page.locator('#percent')).toHaveText('25%');
  await page.mouse.move(...at(0.5), { steps: 8 });
  await expect(page.locator('#commission')).toHaveText('$100.00');
  await page.mouse.move(...at(0.1), { steps: 12 });
  await page.mouse.move(...at(0.95));
  await expect(page.locator('#percent')).toHaveText('10%');
  await page.mouse.up();
});

test('The cost comparison follows the sales volume', async ({ page }) => {
  await page.goto('/');
  const cost = (id: string) => page.locator('[data-service="' + id + '"] .cost');
  await expect(cost('refercent')).toHaveText('$49');
  await expect(cost('tolt')).toHaveText('$179');
  await expect(cost('dub')).toHaveText('$500');
  await page.locator('#volume').fill('5000');
  await expect(cost('refercent')).toHaveText('$49');
  await expect(cost('firstpromoter')).toHaveText('$49');
  await expect(cost('dub')).toHaveText('$140');
  await page.locator('#volume').press('End');
  await expect(cost('refercent')).toHaveText('$49');
  await expect(cost('rewardful')).toHaveText('$299');
  await expect(cost('firstpromoter')).toHaveText('Ask for a quote');
});

test('Each demo answers its control', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const demo = (name: string) => page.locator('[data-demo="' + name + '"]');
  await demo('credit').getByRole('button', { name: 'First click' }).click();
  await expect(demo('credit')).toHaveAttribute('data-credit', 'first');
  await demo('tiers').getByRole('button').click();
  await expect(demo('tiers').locator('.reached')).toHaveCount(2);
  await demo('refund').getByRole('button', { name: 'Refund $50' }).click();
  await expect(demo('refund').locator('.earned')).toHaveText('$30.00');
  await demo('refund').getByRole('button', { name: 'Undo refund' }).click();
  await expect(demo('refund').locator('.earned')).toHaveText('$40.00');
  await demo('hold').getByRole('button').click();
  await expect(demo('hold').getByRole('status')).toHaveText('Ready to pay');
  await demo('links').getByRole('button', { name: 'Video' }).click();
  await expect(demo('links').locator('[data-count="clicks"]')).toHaveText('212');
  await demo('agent').getByRole('button').click();
  await expect(demo('agent').locator('.answer')).toContainText('20% of $49.00');
});

test('Sounds play after a click and stay off after the visitor mutes them', async ({ page }) => {
  await page.addInitScript(() => {
    const start = OscillatorNode.prototype.start;
    OscillatorNode.prototype.start = function (when) {
      document.documentElement.dataset.tones = String(
        Number(document.documentElement.dataset.tones ?? 0) + 1,
      );
      start.call(this, when);
    };
  });
  const tones = () => page.evaluate(() => Number(document.documentElement.dataset.tones ?? 0));
  await page.goto('/');
  const credit = page.locator('[data-demo="credit"]');
  await credit.scrollIntoViewIfNeeded();
  await expect(credit).toHaveAttribute('data-credit', 'first');
  expect(await tones()).toBe(0);
  await credit.getByRole('button', { name: 'Last click' }).click();
  expect(await tones()).toBeGreaterThan(0);
  const toggle = page.getByRole('button', { name: 'Interface sounds' });
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  const before = await tones();
  await credit.getByRole('button', { name: 'First click' }).click();
  expect(await tones()).toBe(before);
  await page.reload();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
});
