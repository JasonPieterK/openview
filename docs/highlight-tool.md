# Highlight tool

A drawing that colours the band between two prices across the full width of the chart.

## Requirements

1. The Shapes group has the tool **Highlight**. Two clicks set the two prices.
2. The bar of a selected Highlight shows quick colours: green, red, orange, blue and gray. The colour picker still gives any colour and opacity.
3. Move, lock, clone, text, templates, delete and save work as for other drawings.
4. The agent tool `draw` accepts `color` for every drawing: one of the five names, `[r,g,b]` or `[r,g,b,a]`. A bad colour returns an error and adds nothing.

## Decisions

- Highlight uses `Look.color` and `Prim::Fill`. The chart already paints a fill at 12% of the line colour, so candles stay readable.
- Highlight has the full width because it marks a price zone. Rectangle marks a zone that is limited in time.
- The quick colours are in one table in `src/draw.rs`. The bar and the agent both read it.

## Limit

A version without this tool cannot read a saved state that contains a Highlight. It keeps the file as `state.bad` and starts with the default settings.
