// Path of Building build codes: URL-safe base64 of zlib-compressed XML.
import zlib from "node:zlib";

export function decodeBuildCode(code) {
  const b64 = code.trim().replace(/-/g, "+").replace(/_/g, "/");
  return zlib.inflateSync(Buffer.from(b64, "base64")).toString("utf8");
}

export function encodeBuildCode(xml) {
  return zlib.deflateSync(Buffer.from(xml, "utf8"), { level: 9 })
    .toString("base64").replace(/\+/g, "-").replace(/\//g, "_");
}
