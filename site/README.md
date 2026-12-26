# The web page

What is in `public/` is <https://copylatch.antoniocogo.com>, in English and, under `/it/`, in Italian. There is nothing to build: `npx wrangler dev` in this folder shows it on your Mac, as it will be online.

- The two languages say the same things. Change both.
- Only what the latest version does, and only numbers that are in `README.md` or `docs/comparison.md`.
- No JavaScript, cookies, statistics, or files from elsewhere. `_headers` makes the browser refuse them. It also asks Cloudflare not to change the pages (`no-transform`), or it could add a script of its own.
- Styles go in `style.css`: those written inside a page are refused too.

- One idea for each section: a short title, two lines, a large picture. What needs more words goes in the questions, or in the pages on GitHub.

The pictures are drawn with the parts of the trailer, in the two languages: run `node pictures.mjs` in [`trailer`](../trailer/README.md) to make them again. The titles are in Archivo, the letters of the trailer, cut down to the Latin ones in bold:

```bash
cd trailer
uvx --from 'fonttools[woff]' fonttools varLib.instancer assets/Archivo.ttf wght=700 wdth=100 -o out/bold.ttf
uvx --from 'fonttools[woff]' pyftsubset out/bold.ttf --flavor=woff2 --output-file=../site/public/font/archivo-700.woff2 \
  --unicodes='U+20-7E,U+A0-FF,U+2013,U+2014,U+2018-201E,U+2026,U+2192' --layout-features='kern,liga,tnum,ccmp,locl,mark'
```

The films and their first pictures, in `public/video`, are made by [`trailer/film.sh`](../trailer/README.md). Safari asks for them in pieces, and Cloudflare does not send static files that way: `video.js` does. It is the only code, and it runs on Cloudflare, not in the page. `card-en.png` and `card-it.png` are what other sites show next to a link, 1200 × 630.

To publish, whoever has the Cloudflare account runs `npx wrangler deploy` in this folder.
