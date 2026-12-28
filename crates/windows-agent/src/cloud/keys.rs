//! Cihaz anahtarı (ES256).
//!
//! Windows: CNG. Önce TPM (`Microsoft Platform Crypto Provider`), kullanılamıyorsa
//! yazılım sağlayıcısı. Anahtar servis hesabına aittir ve **dışa aktarılamaz**
//! olarak oluşturulur; açık metni agent belleğine girmez. Yönetici ya da aynı
//! servis hesabıyla çalışan kod anahtarı *kullanabilir* (ADR-0019 §8).
//!
//! Unix (yalnız geliştirme): 0600 izinli dosya. Ürün koruması değildir.

use device_cloud::KeyStore;
use std::path::Path;

pub fn open(data_dir: &Path) -> Box<dyn KeyStore> {
    #[cfg(windows)]
    {
        let _ = data_dir;
        Box::new(super::keys_cng::CngKeys)
    }
    #[cfg(unix)]
    Box::new(dev::FileKeys(data_dir.join("dev-device-keys")))
}

#[cfg(unix)]
mod dev {
    use device_cloud::machine::KEY_NOT_FOUND;
    use device_cloud::{KeyError, KeyStore};
    use p256::ecdsa::{signature::Signer, Signature, SigningKey};
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::PathBuf;

    const IO: KeyError = KeyError("key_io_failed");

    pub struct FileKeys(pub PathBuf);

    impl FileKeys {
        fn load(&self, name: &str) -> Result<SigningKey, KeyError> {
            let bytes = std::fs::read(self.0.join(name)).map_err(|e| {
                if e.kind() == ErrorKind::NotFound {
                    KeyError(KEY_NOT_FOUND)
                } else {
                    IO
                }
            })?;
            SigningKey::from_slice(&bytes).map_err(|_| IO)
        }
    }

    fn public(k: &SigningKey) -> Result<[u8; 65], KeyError> {
        k.verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .try_into()
            .map_err(|_| IO)
    }

    impl KeyStore for FileKeys {
        fn create(&self, name: &str) -> Result<([u8; 65], String), KeyError> {
            crate::platform::prepare_data_dir(&self.0).map_err(|_| IO)?;
            let mut raw = [0u8; 32];
            // Aralık dışı değer (olasılığı ~2^-32) yeniden çekilir.
            let key = loop {
                std::fs::File::open("/dev/urandom")
                    .and_then(|mut f| f.read_exact(&mut raw))
                    .map_err(|_| IO)?;
                if let Ok(k) = SigningKey::from_slice(&raw) {
                    break k;
                }
            };
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(self.0.join(name))
                .and_then(|mut f| f.write_all(&raw))
                .map_err(|_| IO)?;
            Ok((public(&key)?, name.to_owned()))
        }

        fn public_key(&self, name: &str) -> Result<[u8; 65], KeyError> {
            public(&self.load(name)?)
        }

        fn sign(&self, name: &str, message: &[u8]) -> Result<[u8; 64], KeyError> {
            let s: Signature = self.load(name)?.sign(message);
            Ok(s.to_bytes().into())
        }

        fn delete(&self, name: &str) -> Result<(), KeyError> {
            match std::fs::remove_file(self.0.join(name)) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(IO),
                _ => Ok(()),
            }
        }
    }
}
