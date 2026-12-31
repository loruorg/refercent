import { expect, test } from '@playwright/test';

test('Order amount and rate update the commission', async ({ page }) => {
  await page.goto('/');
  await page.locator('#sale').press('ArrowRight');
  await expect(page.locator('#commission')).toHaveText('$42.00');
  await page.locator('#rate').press('ArrowRight');
  await expect(page.locator('#commission')).toHaveText('$44.10');
  await page.getByRole('link', { name: 'Connect your checkout' }).click();
  await expect(page).toHaveURL(/\/docs$/);
});
