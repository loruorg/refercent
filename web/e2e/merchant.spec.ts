import { randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';

function account() {
  return { name: 'Merchant', email: randomUUID() + '@example.test', password: randomUUID() };
}

async function navigate(page: Page, label: string) {
  const menu = page.getByRole('button', { name: 'Menu', exact: true });
  if (await menu.isVisible()) await menu.click();
  await page.getByRole('link', { name: label, exact: true }).click();
  await expect(page.getByRole('heading', { level: 1, name: label, exact: true })).toBeVisible();
}

test('A merchant can review a sale, pay a commission and record a refund', async ({ page }) => {
  const person = account();
  const partner = account();
  const key = randomUUID();
  const reference = randomUUID();
  await page.goto('/app?mode=signup');
  await page.getByLabel('Your name').fill(person.name);
  await page.getByLabel('Email address').fill(person.email);
  await page.locator('#access input[name=password]').fill(person.password);
  await page.getByRole('button', { name: 'Create account' }).click();
  const dialog = page.getByRole('dialog');
  const submit = async (name: string) => {
    await dialog.last().getByRole('button', { name, exact: true }).click();
    await expect(dialog).toHaveCount(0);
  };
  await page.getByRole('button', { name: 'Create program' }).click();
  await dialog.getByLabel('Program name').fill('Marketing ' + key);
  await dialog.getByLabel('Destination URL').fill('https://merchant.example.test');
  await dialog.getByLabel('Hold period').fill('0');
  await dialog.getByLabel('Commission (%)', { exact: true }).fill('12.5');
  await submit('Create program');
  await navigate(page, 'Partners');
  await page.getByRole('button', { name: 'Add partner' }).click();
  await dialog.getByLabel('Name', { exact: true }).fill('Example partner');
  await dialog.getByLabel('Email address').fill(partner.email);
  await dialog.getByLabel('Referral code').fill(key);
  await submit('Add partner');
  await expect(page.getByText(partner.email)).toBeVisible();

  await navigate(page, 'Sales');
  await page.getByRole('button', { name: 'Record sale' }).click();
  await dialog.getByLabel('Order ID').fill(key);
  await dialog.getByLabel('Sale amount').fill('10000');
  await dialog.getByLabel('Code or ID').fill(key);
  await submit('Record sale');
  await page.getByRole('button', { name: key, exact: true }).click();
  await expect(dialog.getByText('Attribution', { exact: true })).toBeVisible();
  await expect(dialog.getByText('12.5%', { exact: true })).toBeVisible();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await navigate(page, 'Commissions');
  await expect(page.getByRole('table')).toContainText('$12.50');
  await page.getByRole('button', { name: 'Approve', exact: true }).click();
  await submit('Approve');
  await expect(page.getByRole('table')).toContainText('approved');

  await navigate(page, 'Payouts');
  await page.getByRole('button', { name: 'Record payout' }).click();
  await dialog.getByLabel('Payment reference').fill(reference);
  await dialog.getByRole('checkbox').check();
  await submit('Record payout');
  const history = page.getByRole('table', { name: 'Payments' });
  await expect(history).toContainText(reference);
  const download = page.waitForEvent('download');
  await page
    .locator('section')
    .filter({ has: history })
    .getByRole('button', { name: 'Export CSV' })
    .click();
  const csv = await readFile(await (await download).path(), 'utf8');
  expect(csv).toContain(reference);
  expect(csv).toContain('1250');

  await navigate(page, 'Sales');
  await page.getByRole('button', { name: key, exact: true }).click();
  await dialog.getByRole('button', { name: 'Record refund' }).click();
  await dialog.last().getByLabel('Total refunded').fill('2000');
  await submit('Record refund');
  await navigate(page, 'Payouts');
  await expect(page.getByRole('table', { name: 'Balances' })).toContainText('-$2.50');
  await expect(page.getByRole('button', { name: 'Record payout' })).toHaveCount(0);
});

test('A viewer cannot see private partner fields or change a program', async ({
  page,
  request,
}) => {
  const owner = account();
  const viewer = account();
  const partner = account();
  const code = randomUUID();
  await expect(await request.post('/api/signup', { data: owner })).toBeOK();
  const program = await request.post('/api/programs', {
    data: {
      name: 'Viewer test',
      slug: code,
      currency: 'USD',
      website: 'https://example.test',
      commission_bps: 1000,
    },
  });
  await expect(program).toBeOK();
  const created: unknown = await program.json();
  if (
    !created ||
    typeof created !== 'object' ||
    !('id' in created) ||
    !('workspace_id' in created)
  ) {
    throw new Error('The program response did not include a workspace ID.');
  }
  const { id, workspace_id } = created;
  await expect(
    await request.post('/api/partners', {
      data: { program_id: id, name: 'Partner name', email: partner.email, notes: 'Private notes' },
    }),
  ).toBeOK();
  const invitation = await request.post('/api/team', {
    data: { email: viewer.email, role: 'viewer' },
  });
  await expect(invitation).toBeOK();
  const link: unknown = await invitation.json();
  if (!link || typeof link !== 'object' || !('token' in link) || typeof link.token !== 'string')
    throw new Error('Expected an invitation link.');
  await page.goto('/app#team-invite=' + link.token);
  await page.getByRole('link', { name: 'Create an account' }).click();
  await page.getByLabel('Your name').fill(viewer.name);
  await page.getByLabel('Email address').fill(viewer.email);
  await page.locator('#access input[name=password]').fill(viewer.password);
  await page.getByRole('button', { name: 'Create account' }).click();
  const accept = page.getByRole('button', { name: 'Accept invitation' });
  await expect(accept).toBeVisible();
  expect(page.url()).not.toContain(link.token);
  expect((await page.request.post('/api/switch', { data: { workspace_id } })).status()).toBe(404);
  await accept.click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('link', { name: 'Team', exact: true })).toHaveCount(0);
  await page.goto('/app#partners');
  await page.getByRole('button', { name: 'Details' }).click();
  await expect(page.getByRole('dialog')).not.toContainText('Private notes');
  await expect(page.getByRole('dialog')).not.toContainText(partner.email);
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('table')).not.toContainText(partner.email);
  await navigate(page, 'Programs');
  await expect(page.getByRole('button', { name: 'Edit', exact: true })).toHaveCount(0);
  expect(
    (await page.request.patch('/api/programs/' + id, { data: { active: false } })).status(),
  ).toBe(403);
});
