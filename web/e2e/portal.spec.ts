import { randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import type { APIRequestContext, APIResponse, Page } from '@playwright/test';

function identity() {
  return { name: 'Example partner', email: randomUUID() + '@example.test', password: randomUUID() };
}

async function success(response: APIResponse) {
  await expect(response).toBeOK();
  return response;
}

async function record(response: APIResponse): Promise<Record<string, unknown>> {
  const body: unknown = await (await success(response)).json();
  if (!body || typeof body !== 'object' || Array.isArray(body))
    throw new Error('Expected a record.');
  return Object.fromEntries(Object.entries(body));
}

async function merchant(request: APIRequestContext, listed = true) {
  const slug = 'program-' + randomUUID();
  await success(await request.post('/api/signup', { data: identity() }));
  const program = await record(
    await request.post('/api/programs', {
      data: {
        name: 'Studio ' + slug,
        slug,
        public: listed,
        currency: 'USD',
        commission_bps: 2000,
        hold_days: 0,
        min_payout: 1000,
        website: 'https://merchant.example.test',
        terms: 'Use the approved images.',
        auto_approve: false,
      },
    }),
  );
  return { slug, id: String(program.id) };
}

async function authenticate(page: Page, person: ReturnType<typeof identity>, register: boolean) {
  if (register) await page.getByLabel('Your name').fill(person.name);
  const submit = page.locator('#access button[type=submit], #submit');
  await expect(submit).toBeEnabled();
  await page.locator('#access input[name=email]').fill(person.email);
  await page.locator('#access input[name=password]').fill(person.password);
  await submit.click();
}

test('An affiliate can trace a sale through payment and a later refund', async ({
  page,
  browser,
  baseURL,
}) => {
  const owner = page.request;
  const { slug, id } = await merchant(owner);
  const sitemap = await success(await owner.get('/programs/sitemap.xml'));
  expect(sitemap.headers()['content-type']).toContain('application/xml');
  expect(await sitemap.text()).toContain('/programs/' + slug + '</loc>');
  await success(
    await owner.post('/api/creatives', {
      data: { program_id: id, title: 'Media kit', url: 'https://merchant.example.test/assets' },
    }),
  );
  const context = await browser.newContext({ baseURL });
  try {
    const affiliate = await context.newPage();
    const person = identity();
    await affiliate.goto('/programs');
    await affiliate.getByLabel('Find a program').fill(slug);
    await affiliate.getByRole('button', { name: 'Search' }).click();
    await affiliate.getByRole('link', { name: 'Studio ' + slug }).click();
    await expect(affiliate.locator('link[rel=canonical]')).toHaveAttribute(
      'href',
      new RegExp('/programs/' + slug + '$'),
    );
    await expect(affiliate.getByText('Use the approved images.')).toBeVisible();
    await affiliate.getByRole('link', { name: 'Apply to program' }).click();
    await affiliate.locator('#directory').getByRole('link', { name: 'Create account' }).click();
    await authenticate(affiliate, person, true);
    await expect(affiliate.getByText('Use the approved images.')).toBeVisible();
    const stale = await affiliate.request.post('/api/directory/' + slug + '/apply', {
      data: { terms: 'Old terms', accept_terms: true },
    });
    expect(stale.status()).toBe(409);
    await affiliate.locator('textarea[name=application]').fill('I publish a newsletter.');
    await affiliate.getByRole('checkbox').check();
    await affiliate.getByRole('button', { name: 'Send application' }).click();
    await expect(
      affiliate.getByText('The program owner is reviewing your application.'),
    ).toBeVisible();
    await expect(affiliate.locator('#rc-link')).toHaveCount(0);
    const partner = new URL(affiliate.url()).searchParams.get('id');
    expect(partner).toBeTruthy();
    expect((await owner.get('/api/portal/' + partner)).status()).toBe(404);
    const approved = await record(
      await owner.patch('/api/partners/' + partner, { data: { status: 'approved' } }),
    );
    expect(approved.application).toBe('I publish a newsletter.');
    await affiliate.getByRole('button', { name: 'Sign out' }).click();
    await affiliate.getByRole('link', { name: 'Sign in', exact: true }).click();
    await authenticate(affiliate, person, false);
    await affiliate.getByText('Customize link').click();
    await affiliate.getByLabel('Channel', { exact: true }).fill('newsletter');
    await affiliate.getByLabel('Page path').fill('//other.example.test');
    await expect(affiliate.getByRole('button', { name: 'Copy link' })).toBeDisabled();
    await affiliate.getByLabel('Page path').fill('/spring');
    await affiliate.getByRole('button', { name: 'Get QR code' }).click();
    await expect(affiliate.locator('img.rc-qr')).toHaveAttribute('src', /^data:image\/png/);
    const message = await affiliate.locator('#rc-link').inputValue();
    const click = await affiliate.request.get(message, { maxRedirects: 0 });
    expect(click.status()).toBe(307);
    const destination = new URL(click.headers().location);
    expect(destination.origin + destination.pathname).toBe('https://merchant.example.test/spring');
    const clickId = destination.searchParams.get('rc_click');
    expect(clickId).toBeTruthy();
    await affiliate.getByRole('button', { name: 'Resources' }).click();
    await expect(affiliate.getByRole('link', { name: 'Media kit' })).toHaveAttribute(
      'href',
      'https://merchant.example.test/assets',
    );
    const sale = { order_id: randomUUID(), click_id: clickId, currency: 'USD', amount: 10000 };
    const result = await record(await owner.post('/api/conversions', { data: sale }));
    expect(result.commission).toBe(2000);
    expect((await record(await owner.post('/api/conversions', { data: sale }))).status).toBe(
      'duplicate',
    );
    await success(await owner.post('/api/commissions/' + result.id + '/approve'));
    await affiliate.reload();
    await expect(affiliate.getByRole('table', { name: 'Channels' })).toContainText('newsletter');
    await expect(affiliate.locator('.rc-money dd').first()).toHaveText('$20.00 USD');
    await affiliate.getByRole('button', { name: 'Payouts' }).click();
    await affiliate.locator('select[name=payout_method]').selectOption('wise');
    await affiliate.getByLabel('Account email').fill(person.email);
    await affiliate.getByRole('button', { name: 'Save payout details' }).click();
    await expect(affiliate.getByText('Payout details saved.')).toBeVisible();
    const payment = await record(
      await owner.post('/api/payouts', {
        data: { partner_id: partner, amount: 2000, reference: randomUUID() },
      }),
    );
    await affiliate.reload();
    await affiliate.getByRole('button', { name: 'Payouts' }).click();
    const download = affiliate.waitForEvent('download');
    await affiliate.getByRole('button', { name: 'Save CSV' }).click();
    const receipt = await readFile(await (await download).path(), 'utf8');
    expect(receipt).toContain(String(payment.id));
    expect(receipt).toContain(String(result.id));
    expect(receipt).toContain('USD,2000');
    expect(receipt).not.toContain(person.email);
    expect((await owner.get('/api/portal/' + partner + '/statements/' + payment.id)).status()).toBe(
      404,
    );
    await success(
      await owner.post('/api/conversions/' + result.id + '/refund', { data: { refunded: 2500 } }),
    );
    await affiliate.reload();
    await expect(affiliate.locator('.rc-money dd').first()).toHaveText('-$5.00 USD');
    await expect(affiliate.locator('.rc-money dd').last()).toHaveText('$20.00 USD');
  } finally {
    await context.close();
  }
});

test('An invitation works once and only for the intended account', async ({ page, request }) => {
  const { id, slug } = await merchant(request, false);
  expect((await page.request.get('/api/directory/' + slug)).status()).toBe(404);
  expect((await page.request.get('/programs/' + slug)).status()).toBe(404);
  expect(await (await page.request.get('/programs/sitemap.xml')).text()).not.toContain(slug);
  const person = identity();
  const partner = await record(
    await request.post('/api/partners', {
      data: { program_id: id, name: person.name, email: person.email },
    }),
  );
  const issue = async () => record(await request.post('/api/partners/' + partner.id + '/invite'));
  const replaced = await issue();
  const invitation = await issue();
  const claim = (client: APIRequestContext, data: Record<string, unknown>) =>
    client.post('/api/portal/claim', { data });
  expect((await claim(request, invitation)).status()).toBe(403);
  await page.goto('/partners#invite=' + invitation.token);
  await page.getByRole('link', { name: 'Create account' }).click();
  await authenticate(page, person, true);
  const accept = page.getByRole('button', { name: 'Accept invitation' });
  await expect(accept).toBeVisible();
  expect(page.url()).not.toContain(String(invitation.token));
  expect((await claim(page.request, replaced)).status()).toBe(403);
  await accept.click();
  await expect(page.locator('#rc-link')).toBeVisible();
  expect((await claim(page.request, invitation)).status()).toBe(403);
  expect((await request.post('/api/partners/' + partner.id + '/invite')).status()).toBe(404);
});
