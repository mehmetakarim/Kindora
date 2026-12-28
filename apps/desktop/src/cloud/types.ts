// P2.B (ADR-0019) — ebeveyn hesabı ve aile yönetimi. Bu tür ve arayüzlerde
// oturum belirteci YOKTUR: belirteç yalnız Supabase istemcisinin belleğindedir.

export interface Child {
  id: string;
  name: string;
}

export interface Device {
  id: string;
  childId: string;
  name: string;
  status: "active" | "revoked";
  agentVersion: string;
  pairedAt: number;
  /** Son eşitleme (Unix ms); hiç bağlanmadıysa null. */
  lastSeenAt: number | null;
}

/** Bu ailenin kodunu kullandığı, onay bekleyen cihaz. */
export interface PendingPairing {
  id: string;
  deviceName: string;
  checkNumber: string;
  expiresAt: number;
  /** Çocuğun bilgisayarında yönetici izniyle onaylandı (P2.C, ADR-0020). */
  locallyApproved: boolean;
}

/**
 * Yalnız bu hesaba bir kez gösterilen anahtar. Cihazda yönetici izniyle
 * girilince onay tamamlanır; kod ya da QR'ın yerine geçmez.
 */
export interface Claimed {
  requestId: string;
  approvalKey: string;
}

export type RecoveryStatus =
  "claimed" | "reviewing" | "released" | "denied" | "cancelled" | "expired";

/** Bu hesabın açtığı kurtarma başvurusu. Karşı aile hakkında bilgi taşımaz. */
export interface Recovery {
  id: string;
  status: RecoveryStatus;
  checkNumber: string;
  createdAt: number;
}

/** Bu ailenin bir cihazı için başkasının açtığı başvuru. */
export interface RecoveryNotice {
  id: string;
  deviceId: string;
  createdAt: number;
  objected: boolean;
}

export interface Recoveries {
  mine: Recovery[];
  notices: RecoveryNotice[];
}

export interface Family {
  id: string;
  name: string;
  children: Child[];
  devices: Device[];
  pending: PendingPairing[];
}

export interface CloudSource {
  readonly kind: "demo" | "live";
  /** Oturum değişince (çıkış ve süre dolması dahil) çağrılır. */
  onSession(cb: (email: string | null) => void): () => void;
  signUp(email: string, password: string, displayName: string): Promise<void>;
  confirmSignUp(email: string, code: string): Promise<void>;
  resendSignUp(email: string): Promise<void>;
  signIn(email: string, password: string): Promise<void>;
  requestReset(email: string): Promise<void>;
  completeReset(email: string, code: string, password: string): Promise<void>;
  /** Yarım kalan parola sıfırlamayı bırakır. */
  abandonReset(): Promise<void>;
  signOut(): Promise<void>;
  families(): Promise<Family[]>;
  createFamily(name: string): Promise<void>;
  addChild(familyId: string, name: string): Promise<void>;
  renameChild(childId: string, name: string): Promise<void>;
  claimCode(familyId: string, code: string): Promise<Claimed>;
  /** Cihazın kurtarma anahtarını döndürür; bir daha gösterilmez. */
  approvePairing(requestId: string, childId: string, deviceName: string): Promise<string>;
  rejectPairing(requestId: string): Promise<void>;
  revokeDevice(deviceId: string): Promise<void>;
  /** Yeni kurtarma anahtarı; eskisi geçersizleşir. */
  rotateRecoveryKey(deviceId: string): Promise<string>;
  recoveries(): Promise<Recoveries>;
  claimRecovery(code: string): Promise<Claimed>;
  recoverWithKey(requestId: string, recoveryKey: string): Promise<void>;
  withdrawRecovery(requestId: string): Promise<void>;
  objectRecovery(requestId: string): Promise<void>;
}

/** Yalnız kod taşır: sunucu iletisi arayüze ve kayda geçmez. */
export class CloudError extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}
