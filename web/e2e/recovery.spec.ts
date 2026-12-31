import { randomUUID } from 'node:crypto';
import { test, expect } from '@playwright/test';

test('Only the latest recovery code can reset an account and it works once', async ({
  page,
  request,
}) => {
  const user = { name: 'Owner', email: randomUUID() + '@example.test', password: randomUUID() };
  await expect(await request.post('/api/signup', { data: user })).toBeOK();
  const key = await (await request.post('/api/keys', { data: { name: 'Checkout' } })).json();
  const issue = async () =>
    (await (await request.post('/api/recovery', { data: { current: user.password } })).json()).code;
  const first = await issue();
  const code = await issue();
  const reset = { code, email: user.email, password: randomUUID() };
  const invalid = await page.request.post('/api/recovery/reset', {
    data: { ...reset, code: first },
  });
  expect(invalid.status()).toBe(400);
  await page.goto('/app');
  await page.getByRole('button', { name: 'Use recovery code' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Email address').fill(user.email);
  await dialog.getByLabel('Recovery code').fill(code);
  await dialog.getByLabel('New password').fill(reset.password);
  await dialog.getByRole('button', { name: 'Reset password' }).click();
  await expect(dialog).toHaveCount(0);
  expect((await request.get('/api/me')).status()).toBe(401);
  expect(
    (
      await request.get('/api/programs', { headers: { Authorization: 'Bearer ' + key.key } })
    ).status(),
  ).toBe(401);
  expect((await request.post('/api/recovery/reset', { data: reset })).status()).toBe(400);
  await expect(
    await page.request.post('/api/login', {
      data: { email: user.email, password: reset.password },
    }),
  ).toBeOK();
});
