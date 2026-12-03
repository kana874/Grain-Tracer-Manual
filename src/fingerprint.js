async function digestHex(parts) {
  let total = 0;
  for (const part of parts) total += part.byteLength;
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    merged.set(new Uint8Array(part), offset);
    offset += part.byteLength;
  }
  const digest = await crypto.subtle.digest("SHA-256", merged);
  return [...new Uint8Array(digest)].map(v => v.toString(16).padStart(2, "0")).join("");
}

export async function fingerprintSource(file, header) {
  const sampleSize = 64 * 1024;
  const first = await file.slice(0, Math.min(file.size, sampleSize)).arrayBuffer();
  const middleStart = Math.max(0, Math.floor(file.size / 2) - Math.floor(sampleSize / 2));
  const middle = await file.slice(middleStart, Math.min(file.size, middleStart + sampleSize)).arrayBuffer();
  const tailStart = Math.max(0, file.size - sampleSize);
  const tail = await file.slice(tailStart, file.size).arrayBuffer();
  const meta = new TextEncoder().encode(`${file.size}|${header.width}|${header.height}|${header.bitDepth}`).buffer;
  return digestHex([meta, first, middle, tail]);
}

