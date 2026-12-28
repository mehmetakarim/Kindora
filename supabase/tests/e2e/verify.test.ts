// İmza biçimi: Rust tarafıyla ortak sınama değeri (crates/device-cloud/src/protocol.rs).
import assert from "node:assert/strict";
import { test } from "node:test";
import { checkNumber, fromB64url, signingText, thumbprint } from "../../functions/device/verify.ts";

test("imzalanan metin ve denetim sayısı Rust ile aynıdır", async () => {
  const key = new Uint8Array(65).fill(4);
  const thumb = await thumbprint(key);
  assert.equal(
    await signingText("sync", thumb, "1798000000123", "bm9uY2U", new TextEncoder().encode("{}")),
    "KINDORA-DEVICE-V1\nsync\nm9qVvaHvjxth9tRyI_ShGQuZUH122OQ0l7t7F25Zy2U\n1798000000123\nbm9uY2U\nRBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o",
  );
  assert.equal(await checkNumber(key), "793661");
});

test("base64url yalnız kanonik yazımla kabul edilir", () => {
  assert.equal(fromB64url("AA", 1)?.length, 1);
  assert.equal(fromB64url("AB", 1), null); // artık bitler
  assert.equal(fromB64url("AA==", 1), null);
  assert.equal(fromB64url("AA", 2), null);
});
