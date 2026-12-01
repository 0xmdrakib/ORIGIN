# ORIGIN website

The static website lives at [origin.rakibhq.xyz](https://origin.rakibhq.xyz/). `index.html`, `styles.css` and `site.js` are the files served in production. The site needs no package installation or compilation. The artwork and social image are served from `assets/`.

From the project root, preview this directory with Python:

```sh
python -m http.server 4173 --bind 127.0.0.1 --directory website
```

Open `http://127.0.0.1:4173/`. The public link card is `assets/social-card.jpg` at 1200 by 630 pixels.

`tests/browser.cjs` checks the served files at four widths in Chromium with Playwright available on Node’s module path. Run `node website/tests/browser.cjs` from the repository root while the server is running. Pass `--render-card` to regenerate the link image from `design/social-card.html`. Set `ORIGIN_SITE_URL` to check a hosted deployment.
