import { expect, test } from '@playwright/test';

test('A merchant can set, edit and remove commission tiers', async ({ page }) => {
  let program: Record<string, unknown> | undefined;
  let expired = false;
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    switch (new URL(request.url()).pathname) {
      case '/api/me':
        return route.fulfill({
          json: { name: 'Owner', role: 'owner', workspace_name: 'Shop', workspaces: [] },
        });
      case '/api/billing':
        return route.fulfill({ json: { hosted: expired, expires_at: null } });
      case '/api/programs':
      case '/api/programs/store':
        if (request.method() === 'GET') return route.fulfill({ json: program ? [program] : [] });
        expect(request.method()).toBe(program ? 'PATCH' : 'POST');
        if (expired) expect(request.postDataJSON()).toEqual({ active: false });
        program = { ...program, ...request.postDataJSON(), id: 'store' };
        return route.fulfill({ json: program });
      default:
        return route.abort();
    }
  });
  await page.goto('/app#programs');
  await page.getByRole('button', { name: 'Create program' }).click();
  const dialog = page.getByRole('dialog');
  const add = dialog.getByRole('button', { name: 'Add commission tier' });
  const sales = dialog.getByLabel('Prior sales');
  const rate = dialog.getByLabel('Rate (%)');
  const save = dialog.getByRole('button', { name: 'Save changes' });
  const edit = page.getByRole('button', { name: 'Edit', exact: true });
  await dialog.getByLabel('Program name').fill('Store');
  await dialog.getByLabel('Destination URL').fill('https://example.test');
  await dialog.getByLabel('Commission (%)', { exact: true }).fill('10');
  await expect(sales).toHaveCount(0);
  await add.click();
  await sales.fill('5');
  await rate.fill('12.25');
  await add.click();
  await sales.last().fill('5');
  await rate.last().fill('11');
  const create = dialog.getByRole('button', { name: 'Create program' });
  await create.click();
  await expect(dialog.locator('input:invalid')).toHaveCount(2);
  await sales.last().fill('12');
  await rate.last().fill('15');
  await create.click();
  await expect(page.getByRole('table')).toContainText('10% to 15%');
  expect(program).toMatchObject({
    commission_bps: 1000,
    tiers: [
      { sales: 5, commission_bps: 1225 },
      { sales: 12, commission_bps: 1500 },
    ],
  });
  await edit.click();
  await expect(rate.first()).toHaveValue('12.25');
  await dialog.getByRole('button', { name: 'Remove' }).first().click();
  await rate.fill('16.5');
  await save.click();
  await expect(dialog).toHaveCount(0);
  expect(program).toMatchObject({ tiers: [{ sales: 12, commission_bps: 1650 }] });
  await edit.click();
  await dialog.getByLabel('Commission type').selectOption('fixed');
  await expect(add).toBeHidden();
  await expect(dialog).toContainText('removes the percentage tiers');
  await dialog.getByLabel('Flat commission').fill('4.35');
  await save.click();
  await expect(dialog).toHaveCount(0);
  expect(program).toMatchObject({ commission_bps: 0, flat_amount: 435, tiers: [] });
  await edit.click();
  await expect(dialog.getByLabel('Flat commission')).toHaveValue('4.35');
  await dialog.getByLabel('Currency').fill('JPY');
  await save.click();
  await expect(dialog.locator('input:invalid')).toHaveCount(1);
  await dialog.getByLabel('Flat commission').fill('500');
  await dialog.getByLabel('Minimum payout').fill('3000');
  await save.click();
  await expect(dialog).toHaveCount(0);
  expect(program).toMatchObject({ currency: 'JPY', flat_amount: 500, min_payout: 3000 });
  expired = true;
  await page.reload();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await dialog.getByRole('button', { name: 'Pause program' }).click();
  await expect(page.getByRole('table')).toContainText('Paused');
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toHaveCount(0);
});
