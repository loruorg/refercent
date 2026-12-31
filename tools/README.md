# Refercent CLI and MCP server

Read programs, partner codes, sales and payout balances from [Refercent](https://refercent.com).
Run the commands from the repository root with Node.js 24 or later. No packages are required.

Create an account and a key in Integrations. Set `REFERCENT_API_KEY` in the process environment.
Keep the key out of command arguments and agent messages. The tools send only GET requests.
The key can also authorize changes outside these tools.

The default API is `https://api.refercent.com`. For self-hosting, set `API_URL` to your HTTPS
origin, or use `http://localhost:8080` on the same machine. Set it before you supply the key.
The client refuses redirects.

```sh
node tools/refercent.mjs check
node tools/refercent.mjs programs
node tools/refercent.mjs partners
node tools/refercent.mjs report --days 30 --currency USD
node tools/refercent.mjs balances --limit 25
node tools/refercent.mjs sales --q sample-1
```

Use `sale --id` with the UUID from a sales result to see attribution and ledger entries.
Filter reports, balances and sales with `--program-id` or `--partner-id`. Use `--limit` and
`--offset` for the next page of sales or balances. Amounts use the smallest currency unit.
The JSON output preserves large integers as strings.

## For agents

Configure your MCP client to run `node` with the absolute path to `tools/refercent.mjs` and
`mcp` as separate arguments. Pass the environment above to the process. The server uses
standard input and output. It accepts `server/discover` and `initialize`.

Run `node tools/refercent.mjs instructions` to read this guide. Run
`node tools/refercent.mjs --help` for options. Use the dashboard to manage API keys,
approve commissions and record payments. See the [integration guide](https://refercent.com/docs).
