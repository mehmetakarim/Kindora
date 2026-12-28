import { CloudError, type CloudSource, type Family, type Recovery } from "./types";

const DEMO_APPROVAL_KEY = "DEMADEMADEMADEMA";
const DEMO_RECOVERY_KEY = "DEMADEMADEMADEMADEMA";

/**
 * Tarayıcı demosu: bellekteki örnek veri. Ağ yoktur; arayüz her ekranda
 * "örnek veri" uyarısı gösterir. Tauri içinde kullanılmaz.
 */
export function createDemoCloudSource(now: () => number = Date.now): CloudSource {
  let next = 1;
  const id = () => `demo-${String(next++)}`;
  const listeners = new Set<(email: string | null) => void>();
  let email: string | null = null;
  const setEmail = (e: string | null) => {
    email = e;
    for (const cb of listeners) cb(e);
    return Promise.resolve();
  };
  const families: Family[] = [
    {
      id: "demo-family",
      name: "Örnek aile",
      children: [{ id: "demo-child", name: "Örnek çocuk" }],
      devices: [
        {
          id: "demo-device",
          childId: "demo-child",
          name: "Örnek bilgisayar",
          status: "active",
          agentVersion: "0.1.0",
          pairedAt: now() - 86_400_000,
          lastSeenAt: now() - 120_000,
        },
      ],
      pending: [],
    },
  ];
  const family = (fid: string) => {
    const f = families.find((x) => x.id === fid);
    if (!f) throw new CloudError("not_authorized");
    return f;
  };
  const withPending = (rid: string) => {
    const f = families.find((x) => x.pending.some((p) => p.id === rid));
    if (!f) throw new CloudError("pairing_closed");
    f.pending = f.pending.filter((p) => p.id !== rid);
    return f;
  };
  const mine: Recovery[] = [];
  const recovery = (rid: string) => {
    const r = mine.find((x) => x.id === rid);
    if (!r) throw new CloudError("recovery_closed");
    return r;
  };
  const act = (fn: () => void): Promise<void> => Promise.resolve().then(fn);
  return {
    kind: "demo",
    onSession(cb) {
      listeners.add(cb);
      cb(email);
      return () => listeners.delete(cb);
    },
    signUp: () => Promise.resolve(),
    confirmSignUp: (address) => setEmail(address),
    resendSignUp: () => Promise.resolve(),
    signIn: (address) => setEmail(address),
    requestReset: () => Promise.resolve(),
    completeReset: (address) => setEmail(address),
    abandonReset: () => Promise.resolve(),
    signOut: () => setEmail(null),
    families: () => Promise.resolve(structuredClone(families)),
    createFamily: (name) =>
      act(() => void families.push({ id: id(), name, children: [], devices: [], pending: [] })),
    addChild: (fid, name) => act(() => void family(fid).children.push({ id: id(), name })),
    renameChild: (cid, name) =>
      act(() => {
        const c = families.flatMap((f) => f.children).find((x) => x.id === cid);
        if (c) c.name = name;
      }),
    claimCode: (fid) =>
      Promise.resolve().then(() => {
        const requestId = id();
        family(fid).pending.push({
          id: requestId,
          deviceName: "Örnek yeni cihaz",
          checkNumber: "042517",
          expiresAt: now() + 900_000,
          // Demo: cihazdaki onay verilmiş varsayılır.
          locallyApproved: true,
        });
        return { requestId, approvalKey: DEMO_APPROVAL_KEY };
      }),
    approvePairing: (rid, childId, name) =>
      act(
        () =>
          void withPending(rid).devices.push({
            id: id(),
            childId,
            name,
            status: "active",
            agentVersion: "0.1.0",
            pairedAt: now(),
            lastSeenAt: null,
          }),
      ).then(() => DEMO_RECOVERY_KEY),
    rejectPairing: (rid) => act(() => void withPending(rid)),
    revokeDevice: (did) =>
      act(() => {
        const d = families.flatMap((f) => f.devices).find((x) => x.id === did);
        if (d) d.status = "revoked";
      }),
    rotateRecoveryKey: () => Promise.resolve(DEMO_RECOVERY_KEY),
    recoveries: () => Promise.resolve({ mine: structuredClone(mine), notices: [] }),
    claimRecovery: () => {
      const requestId = id();
      mine.unshift({
        id: requestId,
        status: "reviewing",
        checkNumber: "042517",
        createdAt: now(),
      });
      return Promise.resolve({ requestId, approvalKey: DEMO_APPROVAL_KEY });
    },
    recoverWithKey: (rid) => act(() => void (recovery(rid).status = "released")),
    withdrawRecovery: (rid) => act(() => void (recovery(rid).status = "cancelled")),
    objectRecovery: () => Promise.resolve(),
  };
}
