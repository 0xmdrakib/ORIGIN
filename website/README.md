# ORIGIN website

The static website is configured for [origin.rakibhq.xyz](https://origin.rakibhq.xyz/). In Vercel, import the ORIGIN repository and set **Root Directory** to `website`. The project configuration stages the static files in `dist/` without installing dependencies.

From the repository root, build and preview the production files:

```sh
node website/build.mjs
python -m http.server 4173 --bind 127.0.0.1 --directory website/dist
```

Open `http://127.0.0.1:4173/`. The public link card is `assets/social-card.jpg` at 1200 by 630 pixels.

`tests/browser.cjs` checks seven viewport sizes in Chromium, including phone landscape. With Playwright on Node’s module path, run `node website/tests/browser.cjs` from the repository root while the server is running. To regenerate the card, serve `website/` and pass `--render-card-only`. Set `ORIGIN_SITE_URL` to check a hosted deployment.
