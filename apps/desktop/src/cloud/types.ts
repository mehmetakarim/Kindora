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
  claimCode(familyId: string, code: string): Promise<void>;
  approvePairing(requestId: string, childId: string, deviceName: string): Promise<void>;
  rejectPairing(requestId: string): Promise<void>;
  revokeDevice(deviceId: string): Promise<void>;
}

/** Yalnız kod taşır: sunucu iletisi arayüze ve kayda geçmez. */
export class CloudError extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}
