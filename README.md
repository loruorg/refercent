# Refercent

[Refercent](https://refercent.com) is open source affiliate software for Stripe and Turmite. Run it on your own server with Docker Compose or use the [hosted service](https://refercent.com/pricing).

Set a percentage or a flat commission for each program. Choose which click earns the commission and how long renewals count. Open a sale to see the referral, the rule that applied and the effect of each refund.

Partners can [find programs](https://refercent.com/programs), build referral links and download payout statements. When commissions clear the hold period and meet the minimum payout, export the balances as CSV. Send the money through your payment service, then record the payment reference in Refercent.

## Self-host Refercent

Install Git and Docker with the Compose plugin. Run these commands in a terminal.

```sh
git clone https://github.com/loruorg/refercent.git
cd refercent || exit 1
./scripts/configure.sh
docker compose up --build
```

Compose starts PostgreSQL and the Rust service. The service applies database migrations and serves the Astro site. When [the health check](http://localhost:8080/health) returns `{"status":"ok"}`, [create an account](http://localhost:8080/app?mode=signup).

Self-hosting requires no Refercent subscription. Leave `BILLING_PLANS` unset. Connect your own payment providers in Integrations.

## Test a sale locally

Use a test workspace. The example records a sale without charging a customer.

1. In Programs, create an active USD program with a 20% commission. Use `https://shop.example.com` as the destination.
2. In Partners, add an approved partner with referral code `river`. Leave the custom rate blank.
3. In Integrations, create an API key. Copy it when it appears.
4. In another Bash terminal, run this example with curl. Paste the key at the prompt.

```bash
(
  read -r -s -p "Refercent API key: " key || exit 1
  printf '\n'
  printf 'Authorization: Bearer %s\n' "$key" |
    curl --silent --show-error --fail-with-body \
      --header @- \
      --header 'Content-Type: application/json' \
      --data '{"order_id":"sample-1","amount":5000,"currency":"USD","code":"river"}' \
      http://localhost:8080/api/conversions
)
```

Open Sales and select `sample-1`. The API uses the smallest currency unit. In USD, `5000` means $50.00. The pending commission is `1000`, or $10.00. Send the same request again to check that the API returns `duplicate` and the commission stays at $10.00.

## Invite partners and teammates

Open Partners to import a CSV file or add one partner. Copy an invitation link and send it to the person whose email you entered. Public programs also accept applications through the directory.

In Team, choose the role before you share the invitation. Each link works once. You can cancel an invitation before the recipient accepts it.

## Connect a checkout

Give Refercent a public HTTPS address for webhooks. In Integrations, copy the tracking script to your landing and checkout pages. Send `window.Refercent.clickId` to your server with the order. Keep API keys and signing secrets on the server.

Use `POST /api/conversions` for sales outside these providers. Sending the same purchase through a webhook and the manual API can credit a partner twice.

### Stripe Checkout

Register the webhook URL and events shown in Connect Stripe. Save the signing secret in Refercent. Set `client_reference_id` to the click ID. For a subscription, also set `subscription_data.metadata.refercent_click` to that ID.

### Turmite

Register the webhook URL shown in Connect Turmite and save the signing secret. Before you create an invoice, send the order to `POST /api/orders/turmite` with your Refercent API key. Include `order_id`, `amount`, `currency` and `click_id`. Use the same order ID on the invoice. Refercent credits the partner when Turmite reports `finished`.

## Operate the service

Use the [CLI or MCP server](tools/README.md) to read reports and check individual orders. Both work with your own API server.

In Account, select Create recovery code. Store it in your password manager. To recover an account, select Use recovery code on the sign-in page. A reset ends all sessions and revokes your API keys. Create new keys for any integrations. Changing your password cancels your old recovery code.

Set `SITE_URL` to your public HTTPS origin before you build for production. Route requests to port 8080. Back up PostgreSQL and keep `ENCRYPTION_KEY` in a separate secret store. You need the original key to read the saved webhook secrets after a restore.

See the [contributor guide](CONTRIBUTING.md) for local tests. Report security issues [in private](SECURITY.md).

## Star History

<a href="https://gitdebt.com/loruorg/refercent?ref=readme">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.gitdebt.com/api/repos/loruorg/refercent/chart.svg?theme=dark&animate=1" />
    <img alt="Cumulative GitHub stars for loruorg/refercent over time" src="https://api.gitdebt.com/api/repos/loruorg/refercent/chart.svg?theme=light&animate=1" />
  </picture>
</a>

## Contributors

<a href="https://gitdebt.com/loruorg/refercent?ref=readme">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.gitdebt.com/api/repos/loruorg/refercent/stats/contributors.svg?theme=dark&animate=1" />
    <img alt="Everyone who has landed commits in loruorg/refercent, ranked by commit count" src="https://api.gitdebt.com/api/repos/loruorg/refercent/stats/contributors.svg?theme=light&animate=1" />
  </picture>
</a>

## License

[GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`).
