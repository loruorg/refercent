# Refercent

## Layout

Keep the interface compact. Use the shared tokens in web/src/styles/global.css.
Text is 15 px on the site and 13.5 px in the app. A control is 36 px high on the site and 32 px in the app. On a touch screen it is 44 px.
Group content on a filled surface with a large radius. Put a demo in a smaller stage inside that surface. Use space between groups, not lines or borders.
Hide a control that has nothing to do, such as search on a table with eight rows.

## Type and color

Use Bricolage Grotesque for headings and amounts. Set amounts with the `figures` class, because the tabular commas in Schibsted Grotesk are too wide. Use Schibsted Grotesk for text.
Use the emerald accent for links, primary actions and the main series in a chart. Use gray for the other series. Use the danger color for an action that removes access or money.
The coins and the logo come from scripts/brand. Emerald is the merchant's share and gold is the partner's share.
Display the currency with money. People type normal amounts. The API uses the smallest currency unit.

## Motion

Motion shows a change of state or explains a rule. Use `--ease-out` for things that arrive and `--ease-in-out` for things that move. Keep app motion under 330 ms.
Animate transform, opacity or clip-path. Content is visible before a script runs. With reduced motion, keep color and opacity changes and drop movement.
A demo on the home page runs once when it scrolls into view, without sound. After that it waits for a click.

## Sound

All sounds come from web/src/lib/sound.ts and stay quiet. Play one sound for one action of the user, never for a page load or a preview.
`tap` is a choice, `open` and `close` are dialogs, `copy` is the clipboard, `done` is a saved change, `coin` is a payment, `error` is a failure and `tick` is a slider step.
Put the sound button in the header of each page that has sounds.

## Words

Explain a commission in a full sentence. Do not show API values such as `accrue` or `below_minimum`.
Identify sample data where it appears.
