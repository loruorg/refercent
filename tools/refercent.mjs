#!/usr/bin/env node
import { readFile } from 'node:fs/promises';
import { parseArgs } from 'node:util';
import { InputError, message, read, tools } from './api.mjs';

const help = `Run node tools/refercent.mjs COMMAND [options]
  check          Verify the API key and connection
  programs       List program rules
  partners       List partner codes and status
  report         Read totals [--days 30] [--currency USD]
  balances       Read payout balances
  sales          Find sales [--q ORDER_OR_CODE]
  sale           Read attribution and ledger entries --id UUID
  mcp            Serve read-only MCP tools over stdio

Use --program-id or --partner-id with report, sales and balances.
Use --limit and --offset with sales and balances. Results are JSON.

For agents
  Run node tools/refercent.mjs instructions for setup and examples.`;

process.stdout.on('error', error => process.exit(error.code === 'EPIPE' ? 0 : 1));

async function main([command, ...args]) {
  if (!command || command === '--help' || command === 'help') return console.log(help);
  if (['instructions', 'check', 'mcp'].includes(command) && args.length) {
    throw new InputError('This command accepts no options.');
  }
  if (command === 'instructions') {
    return process.stdout.write(await readFile(new URL('README.md', import.meta.url)));
  }
  if (command === 'mcp') return (await import('./mcp.mjs')).serve();
  if (command === 'check') {
    const programs = await read('programs', {});
    if (!Array.isArray(programs)) throw new InputError('Check API_URL. Expected a list of programs.');
    return console.log(JSON.stringify({ connected: true, programs: programs.length }));
  }
  const tool = tools.find(t => t.name === command);
  if (!tool) throw new InputError('Unknown command. Run node tools/refercent.mjs --help.');
  const options = Object.fromEntries(Object.keys(tool.inputSchema.properties)
    .map(key => [key.replaceAll('_', '-'), { type: 'string', multiple: true }]));
  let values;
  try {
    ({ values } = parseArgs({ args, options }));
  } catch {
    throw new InputError('Check the command options with --help.');
  }
  const fields = {};
  for (const [flag, valuesForFlag] of Object.entries(values)) {
    if (valuesForFlag.length !== 1) throw new InputError('Use each option once.');
    fields[flag.replaceAll('-', '_')] = valuesForFlag[0];
  }
  console.log(JSON.stringify(await read(command, fields, undefined, true)));
}

main(process.argv.slice(2)).catch(error => {
  console.error(message(error));
  process.exitCode = 1;
});
