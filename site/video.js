// Safari plays a film only from a server that sends it in pieces, and Cloudflare sends static
// files whole. This answers for /video/ only: the pages do not pass through here.
export default {
  async fetch(request, env) {
    const file = await env.ASSETS.fetch(request);
    const headers = new Headers(file.headers);
    headers.set("Accept-Ranges", "bytes");
    const [, from, to] = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get("Range")) ?? [];
    const changed = (request.headers.get("If-Range") ?? headers.get("ETag")) !== headers.get("ETag");
    if (request.method !== "GET" || file.status !== 200 || !(from || to) || changed) {
      return new Response(file.body, { status: file.status, headers });
    }
    const bytes = await file.arrayBuffer();
    const size = bytes.byteLength;
    const start = from ? Number(from) : Math.max(0, size - Number(to));
    const end = from && to ? Math.min(Number(to), size - 1) : size - 1;
    headers.delete("Content-Length");
    if (start > end) {
      headers.set("Content-Range", `bytes */${size}`);
      return new Response(null, { status: 416, headers });
    }
    headers.set("Content-Range", `bytes ${start}-${end}/${size}`);
    return new Response(bytes.slice(start, end + 1), { status: 206, headers });
  },
};
