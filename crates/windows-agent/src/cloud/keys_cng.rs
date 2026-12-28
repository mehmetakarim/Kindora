//! CNG (NCrypt) anahtar deposu. Bkz. [`super::keys`].

use device_cloud::machine::KEY_NOT_FOUND;
use device_cloud::{KeyError, KeyStore};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Security::Cryptography::{
    NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
    NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty, NCryptSignHash,
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    MS_KEY_STORAGE_PROVIDER, MS_PLATFORM_CRYPTO_PROVIDER, NCRYPT_EXPORT_POLICY_PROPERTY,
    NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG,
};

const NTE_BAD_KEYSET: i32 = 0x8009_0016_u32 as i32;
const NTE_NO_KEY: i32 = 0x8009_000D_u32 as i32;

pub struct CngKeys;

/// Serbest bırakılan NCrypt tanıtıcısı.
struct Handle(NCRYPT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: bu nesnenin sahip olduğu, henüz bırakılmamış tanıtıcı.
            unsafe { NCryptFreeObject(self.0) };
        }
    }
}

fn ok(status: i32, code: &'static str) -> Result<(), KeyError> {
    if status == 0 {
        Ok(())
    } else {
        // Yalnız işlem ve durum kodu; anahtar adı ya da içeriği yok.
        crate::log::event(
            "device_key_error",
            &[("op", code.into()), ("status", format!("0x{status:08x}"))],
        );
        Err(KeyError(code))
    }
}

/// `false`: TPM, `true`: yazılım.
fn provider(software: bool) -> Result<Handle, i32> {
    let name = if software {
        MS_KEY_STORAGE_PROVIDER
    } else {
        MS_PLATFORM_CRYPTO_PROVIDER
    };
    let mut h: NCRYPT_PROV_HANDLE = 0;
    // SAFETY: çıktı işaretçisi geçerli; ad sabit, sıfır sonlu.
    let s = unsafe { NCryptOpenStorageProvider(&mut h, name, 0) };
    if s == 0 {
        Ok(Handle(h))
    } else {
        Err(s)
    }
}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

fn open_in(software: bool, name: &str) -> Result<Handle, i32> {
    let p = provider(software)?;
    let name = wide(name);
    let mut k: NCRYPT_KEY_HANDLE = 0;
    // SAFETY: sağlayıcı tanıtıcısı ve sıfır sonlu ad çağrı boyunca geçerli.
    let s = unsafe { NCryptOpenKey(p.0, &mut k, name.as_ptr(), 0, NCRYPT_SILENT_FLAG) };
    if s == 0 {
        Ok(Handle(k))
    } else {
        Err(s)
    }
}

fn missing(status: i32) -> bool {
    status == NTE_BAD_KEYSET || status == NTE_NO_KEY
}

const TPM: &str = "tpm:";
const SOFTWARE: &str = "sw:";

/// Anahtarın sağlayıcısı oluşturulurken ada yazılır ve yalnız ona sorulur:
/// TPM'siz bilgisayarda TPM sağlayıcısının hatası "anahtar yok" demek değildir,
/// geçici TPM hatası da eşleştirmeyi kaldırmamalıdır.
fn open_key(name: &str) -> Result<Handle, KeyError> {
    let known = [(TPM, false), (SOFTWARE, true)]
        .into_iter()
        .find_map(|(prefix, software)| Some((software, name.strip_prefix(prefix)?)));
    if let Some((software, bare)) = known {
        return open_in(software, bare).map_err(|s| {
            KeyError(if missing(s) {
                KEY_NOT_FOUND
            } else {
                "key_open_failed"
            })
        });
    }
    // Yalın ad: oluşturma, sağlayıcı kaydedilemeden kesildi (yalnız temizlik).
    let tpm = match open_in(false, name) {
        Ok(h) => return Ok(h),
        Err(s) => s,
    };
    match open_in(true, name) {
        Ok(h) => Ok(h),
        Err(s) if missing(s) && missing(tpm) => Err(KeyError(KEY_NOT_FOUND)),
        Err(_) => Err(KeyError("key_open_failed")),
    }
}

fn create_in(software: bool, name: &str) -> Result<Handle, KeyError> {
    // TPM'siz bilgisayarda beklenen durumdur; kayda yazılmaz.
    let p = provider(software).map_err(|_| KeyError("key_provider_failed"))?;
    let name = wide(name);
    let mut k: NCRYPT_KEY_HANDLE = 0;
    // SAFETY: geçerli tanıtıcı ve sıfır sonlu dizeler. Bayrak 0: geçerli
    // kullanıcının (servis hesabı) anahtar deposu, var olanın üzerine yazmaz.
    ok(
        unsafe {
            NCryptCreatePersistedKey(
                p.0,
                &mut k,
                BCRYPT_ECDSA_P256_ALGORITHM,
                name.as_ptr(),
                0,
                0,
            )
        },
        "key_create_failed",
    )?;
    let k = Handle(k);
    let policy = 0u32.to_le_bytes(); // hiçbir biçimde dışa aktarılamaz
                                     // SAFETY: 4 baytlık özellik değeri çağrı boyunca geçerli.
    ok(
        unsafe {
            NCryptSetProperty(
                k.0,
                NCRYPT_EXPORT_POLICY_PROPERTY,
                policy.as_ptr(),
                policy.len() as u32,
                NCRYPT_SILENT_FLAG,
            )
        },
        "key_policy_failed",
    )?;
    // SAFETY: sonlandırılmamış, geçerli anahtar tanıtıcısı.
    ok(
        unsafe { NCryptFinalizeKey(k.0, NCRYPT_SILENT_FLAG) },
        "key_finalize_failed",
    )?;
    Ok(k)
}

fn export_public(k: &Handle) -> Result<[u8; 65], KeyError> {
    // BCRYPT_ECCKEY_BLOB: magic (4) + koordinat boyu (4) + X (32) + Y (32)
    let mut blob = [0u8; 72];
    let mut len = 0u32;
    // SAFETY: arabellek ve uzunluğu geçerli; parametre listesi yok.
    ok(
        unsafe {
            NCryptExportKey(
                k.0,
                0,
                BCRYPT_ECCPUBLIC_BLOB,
                std::ptr::null(),
                blob.as_mut_ptr(),
                blob.len() as u32,
                &mut len,
                NCRYPT_SILENT_FLAG,
            )
        },
        "key_export_failed",
    )?;
    if len != 72
        || blob[..4] != BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()
        || blob[4..8] != 32u32.to_le_bytes()
    {
        return Err(KeyError("key_export_failed"));
    }
    let mut out = [4u8; 65];
    out[1..].copy_from_slice(&blob[8..]);
    Ok(out)
}

fn sign_with(k: &Handle, message: &[u8]) -> Result<[u8; 64], KeyError> {
    let hash = Sha256::digest(message);
    let mut sig = [0u8; 64];
    let mut len = 0u32;
    // SAFETY: özet ve imza arabellekleri geçerli; ECDSA'da dolgu bilgisi yok.
    ok(
        unsafe {
            NCryptSignHash(
                k.0,
                std::ptr::null(),
                hash.as_ptr(),
                hash.len() as u32,
                sig.as_mut_ptr(),
                sig.len() as u32,
                &mut len,
                NCRYPT_SILENT_FLAG,
            )
        },
        "key_sign_failed",
    )?;
    if len == 64 {
        Ok(sig)
    } else {
        Err(KeyError("key_sign_failed"))
    }
}

/// Anahtarı siler. NCryptDeleteKey başarılıysa tanıtıcıyı da bırakır.
fn delete_handle(mut k: Handle) -> Result<(), KeyError> {
    // SAFETY: geçerli anahtar tanıtıcısı.
    ok(
        unsafe { NCryptDeleteKey(k.0, NCRYPT_SILENT_FLAG) },
        "key_delete_failed",
    )?;
    k.0 = 0;
    Ok(())
}

impl KeyStore for CngKeys {
    fn create(&self, name: &str) -> Result<([u8; 65], String), KeyError> {
        for software in [false, true] {
            let Ok(k) = create_in(software, name) else {
                continue;
            };
            // Sağlayıcının gerçekten imzalayabildiği görülmeden kullanılmaz.
            match export_public(&k).and_then(|p| sign_with(&k, b"kindora-self-test").map(|_| p)) {
                Ok(public) => {
                    let kind = if software { "software" } else { "tpm" };
                    crate::log::event("device_key_created", &[("provider", kind.into())]);
                    let prefix = if software { SOFTWARE } else { TPM };
                    return Ok((public, format!("{prefix}{name}")));
                }
                Err(_) => delete_handle(k)?,
            }
        }
        Err(KeyError("key_create_failed"))
    }

    fn public_key(&self, name: &str) -> Result<[u8; 65], KeyError> {
        export_public(&open_key(name)?)
    }

    fn sign(&self, name: &str, message: &[u8]) -> Result<[u8; 64], KeyError> {
        sign_with(&open_key(name)?, message)
    }

    fn delete(&self, name: &str) -> Result<(), KeyError> {
        match open_key(name) {
            Ok(k) => delete_handle(k),
            Err(KeyError(KEY_NOT_FOUND)) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Cryptography::BCRYPT_ECCPRIVATE_BLOB;

    #[test]
    fn a_key_signs_but_its_private_part_cannot_be_exported() {
        let name = format!("KindoraTest-{}", std::process::id());
        let (public, name) = CngKeys.create(&name).unwrap();
        assert_eq!(CngKeys.public_key(&name).unwrap(), public);
        assert_ne!(CngKeys.sign(&name, b"x").unwrap(), [0; 64]);
        let k = open_key(&name).unwrap();
        let mut out = [0u8; 256];
        let mut n = 0u32;
        // SAFETY: geçerli tanıtıcı; tampon ve uzunluk birbirine uyar.
        let s = unsafe {
            NCryptExportKey(
                k.0,
                0,
                BCRYPT_ECCPRIVATE_BLOB,
                std::ptr::null(),
                out.as_mut_ptr(),
                out.len() as u32,
                &mut n,
                NCRYPT_SILENT_FLAG,
            )
        };
        assert_ne!(s, 0, "özel anahtar dışarı aktarılabildi");
        drop(k);
        CngKeys.delete(&name).unwrap();
        assert_eq!(
            CngKeys.sign(&name, b"x").unwrap_err(),
            KeyError(KEY_NOT_FOUND)
        );
        CngKeys.delete(&name).unwrap();
    }
}
