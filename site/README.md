# The web page

What is in `public/` is <https://copylatch.antoniocogo.com>, in English and, under `/it/`, in Italian. There is nothing to build: open `index.html` through any local web server, for example `python3 -m http.server --directory public`.

- The two languages say the same things. Change both.
- Only what the latest version does, and only numbers that are in `README.md` or `docs/comparison.md`.
- No JavaScript, cookies, statistics, or files from elsewhere. `_headers` makes the browser refuse them. It also asks Cloudflare not to change the pages (`no-transform`), or it could add a script of its own.
- Styles go in `style.css`: those written inside a page are refused too.

The pictures come from `docs/images` and `assets`. To make them again, from the main folder:

```bash
for look in light dark; do
  cwebp -q 90 -sharp_yuv docs/images/panel-$look.png -o site/public/img/panel-$look.webp
done
gif2webp -lossy -q 82 -m 6 docs/images/demo.gif -o site/public/img/demo.webp
```

The film is an animated picture because Safari asks for videos in pieces, and Cloudflare does not send static files that way. `demo-still.webp` is the film at 2.6 seconds, shown until someone starts it. `card-en.png` and `card-it.png` are what other sites show next to a link, 1200 × 630.

To publish, whoever has the Cloudflare account runs `npx wrangler deploy` in this folder.
