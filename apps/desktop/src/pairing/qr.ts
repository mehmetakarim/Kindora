import qrcode from "qrcode-generator";
import { formatCode } from "../cloud/model";

/** QR yalnız ekrandaki kodu taşır; tek başına yetki vermez. */
export function pairingUri(code: string): string {
  return `kindora://pair?v=1&code=${formatCode(code)}`;
}

/** QR'ı tek bir SVG yoluna çevirir (HTML eklenmez). */
export function qrPath(text: string): { size: number; d: string } {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const size = qr.getModuleCount();
  let d = "";
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) if (qr.isDark(y, x)) d += `M${String(x)} ${String(y)}h1v1h-1z`;
  return { size, d };
}
