import { expect, test } from '@playwright/test';

test('CSV preview rejects invalid rows and retries only missing partners', async ({ page }) => {
  const saved: Record<string, unknown>[] = [];
  const attempts: string[] = [];
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    switch (new URL(request.url()).pathname) {
      case '/api/me':
        return route.fulfill({
          json: { name: 'Owner', role: 'owner', workspace_name: 'Shop', workspaces: [] },
        });
      case '/api/billing':
        return route.fulfill({ json: { hosted: false } });
      case '/api/programs':
        return route.fulfill({
          json: [
            { id: 'retail', name: 'Retail' },
            { id: 'store', name: 'Store' },
          ],
        });
      case '/api/partners': {
        if (request.method() === 'GET') return route.fulfill({ json: saved });
        const body: Record<string, unknown> = request.postDataJSON();
        expect(body.program_id).toBe('store');
        const email = String(body.email);
        attempts.push(email);
        if (email === 'two@example.test' && attempts.length === 2)
          return route.fulfill({ status: 503, json: { error: 'Try again.' } });
        saved.push({
          ...body,
          commission_bps: null,
          id: String(attempts.length),
          code: body.code || 'auto',
          created_at: new Date().toISOString(),
        });
        if (email === 'lost@example.test') return route.abort();
        return route.fulfill({ json: saved.at(-1) });
      }
      default:
        return route.abort();
    }
  });
  await page.goto('/app#partners');
  await page.getByRole('button', { name: 'Import CSV' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Program').selectOption('store');
  const file = dialog.getByLabel('CSV file');
  const load = (text: string) =>
    file.setInputFiles({
      name: 'partners.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(text),
    });
  await load('email,email\ntest@example.test,other@example.test');
  await expect(dialog).toContainText('Use name and email');
  await load('name,email\n' + 'One,one@example.test\n'.repeat(501));
  await expect(dialog).toContainText('up to 500 partners');
  await load(
    '\uFEFFname,email,code,coupon\r\n"One, ""Ray""",ONE@example.test,ONE,save\r\nTwo,two@example.test,,\r\nDuplicate,one@example.test,,\r\nBad,bad-email,,',
  );
  await expect(dialog).toContainText('One, "Ray"');
  await expect(dialog).toContainText('2 remaining, 2 skipped');
  expect(attempts).toEqual([]);
  await dialog.getByRole('button', { name: 'Import partners', exact: true }).click();
  await expect(dialog).toContainText('1 imported, 1 remaining, 2 skipped');
  await dialog.getByRole('button', { name: 'Retry remaining rows' }).click();
  await expect(dialog).toContainText('2 imported, 0 remaining, 2 skipped');
  expect(attempts).toEqual(['one@example.test', 'two@example.test', 'two@example.test']);
  expect(saved[0]).toMatchObject({ name: 'One, "Ray"', code: 'one', coupon: 'SAVE' });
  await load('name,email\nOne,one@example.test');
  await expect(dialog).toContainText('0 remaining, 1 skipped');
  await expect(dialog.getByRole('button', { name: 'Import partners', exact: true })).toHaveCount(0);
  await load('name,email\nLost,lost@example.test');
  await dialog.getByRole('button', { name: 'Import partners', exact: true }).click();
  await dialog.getByRole('button', { name: 'Retry remaining rows' }).click();
  await expect(dialog).toContainText('Already in this program.');
  expect(attempts.filter((email) => email === 'lost@example.test')).toHaveLength(1);
});
