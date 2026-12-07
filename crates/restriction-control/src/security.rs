//! Dosya ve klasör güvenlik tanımlayıcısının değerlendirilmesi (saf).
//!
//! Windows katmanı gerçek tanımlayıcıyı açık tanıtıcı üzerinden okuyup
//! [`SecurityDescription`]'a çevirir; karar burada verilir, böylece kurallar
//! her platformda birim testiyle sınanır.
//!
//! Model **izin listesidir** (yasak listesi değil): yalnız güvenilen
//! kimlikler sahip olabilir veya yazma türü bir hak taşıyabilir. Güvenilen
//! listede olmayan **herhangi** bir SID (Users, Everyone, Authenticated Users,
//! tek bir kullanıcı, LocalService …) yazabiliyorsa istek reddedilir. Karar
//! görünen kullanıcı adına değil SID'lere ve erişim maskelerine dayanır.

/// SYSTEM.
pub const SID_SYSTEM: &str = "S-1-5-18";
/// BUILTIN\Administrators.
pub const SID_ADMINISTRATORS: &str = "S-1-5-32-544";
/// NT SERVICE\TrustedInstaller.
pub const SID_TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
/// CREATOR OWNER: gerçek bir belirteçle eşleşmez; sahibin yerini tutar.
pub const SID_CREATOR_OWNER: &str = "S-1-3-0";
/// OWNER RIGHTS: yalnız nesnenin sahibine uygulanır (sahip ayrıca denetlenir).
pub const SID_OWNER_RIGHTS: &str = "S-1-3-4";
/// NT AUTHORITY\LocalService (agent hesabı): **yazma yetkisi olmamalıdır**.
pub const SID_LOCAL_SERVICE: &str = "S-1-5-19";

/// Sahip olabilecek kimlikler.
pub const TRUSTED_OWNERS: [&str; 3] = [SID_SYSTEM, SID_ADMINISTRATORS, SID_TRUSTED_INSTALLER];
/// Yazma türü hak taşıyabilecek kimlikler.
pub const TRUSTED_WRITERS: [&str; 5] = [
    SID_SYSTEM,
    SID_ADMINISTRATORS,
    SID_TRUSTED_INSTALLER,
    SID_CREATOR_OWNER,
    SID_OWNER_RIGHTS,
];

// Erişim maskesi bitleri (winnt.h). Dosya ve klasör için aynı bitler farklı
// adlar taşır: 0x2 = FILE_WRITE_DATA / FILE_ADD_FILE, 0x4 = FILE_APPEND_DATA /
// FILE_ADD_SUBDIRECTORY, 0x40 = FILE_DELETE_CHILD.
pub const FILE_WRITE_DATA: u32 = 0x0002;
pub const FILE_APPEND_DATA: u32 = 0x0004;
pub const FILE_WRITE_EA: u32 = 0x0010;
pub const FILE_DELETE_CHILD: u32 = 0x0040;
pub const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
pub const DELETE: u32 = 0x0001_0000;
pub const WRITE_DAC: u32 = 0x0004_0000;
pub const WRITE_OWNER: u32 = 0x0008_0000;
pub const GENERIC_ALL: u32 = 0x1000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;

/// İçeriği, varlığı veya izinleri değiştirmeye yarayan bütün haklar.
pub const WRITE_LIKE_MASK: u32 = FILE_WRITE_DATA
    | FILE_APPEND_DATA
    | FILE_WRITE_EA
    | FILE_DELETE_CHILD
    | FILE_WRITE_ATTRIBUTES
    | DELETE
    | WRITE_DAC
    | WRITE_OWNER
    | GENERIC_ALL
    | GENERIC_WRITE;

/// `ACCESS_ALLOWED_ACE_TYPE`.
pub const ACE_ALLOW: u8 = 0;
/// `ACCESS_DENIED_ACE_TYPE`.
pub const ACE_DENY: u8 = 1;
/// `INHERIT_ONLY_ACE`: nesnenin kendisine uygulanmaz.
pub const ACE_FLAG_INHERIT_ONLY: u8 = 0x08;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ace {
    pub ace_type: u8,
    pub flags: u8,
    pub mask: u32,
    /// Metin biçiminde SID (`S-1-…`).
    pub sid: String,
}

/// Bir nesnenin sahibi ve isteğe bağlı erişim listesi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityDescription {
    pub owner: String,
    /// `None`: DACL yok (NULL DACL) — herkes tam erişir.
    pub dacl: Option<Vec<Ace>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityRejection {
    /// Sahip güvenilen kimliklerden değil (sahip izinleri değiştirebilir).
    UntrustedOwner { sid: String },
    /// DACL yok: erişim sınırsız.
    NullDacl,
    /// Güvenilmeyen bir kimlik yazma türü hak taşıyor.
    WritableBy { sid: String, mask: u32 },
    /// Tanınmayan ACE türü: ne verdiği bilinmediği için reddedilir.
    UnsupportedAce { ace_type: u8 },
}

impl SecurityRejection {
    pub fn code(&self) -> &'static str {
        match self {
            SecurityRejection::UntrustedOwner { .. } => "untrusted_owner",
            SecurityRejection::NullDacl => "null_dacl",
            SecurityRejection::WritableBy { .. } => "writable_by_untrusted",
            SecurityRejection::UnsupportedAce { .. } => "unsupported_ace",
        }
    }
}

impl std::fmt::Display for SecurityRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecurityRejection::UntrustedOwner { sid } => write!(f, "{}: {sid}", self.code()),
            SecurityRejection::WritableBy { sid, mask } => {
                write!(f, "{}: {sid} mask={mask:#x}", self.code())
            }
            SecurityRejection::UnsupportedAce { ace_type } => {
                write!(f, "{}: type={ace_type}", self.code())
            }
            SecurityRejection::NullDacl => f.write_str(self.code()),
        }
    }
}

fn trusted(list: &[&str], sid: &str) -> bool {
    list.iter().any(|t| t.eq_ignore_ascii_case(sid))
}

/// Nesneyi yalnız güvenilen kimliklerin değiştirebildiğini doğrular.
///
/// - Sahip güvenilen olmalıdır.
/// - DACL bulunmalıdır.
/// - Nesneye uygulanan (inherit-only olmayan) her izin ACE'si ya güvenilen bir
///   kimliğe aittir ya da hiçbir yazma türü hak içermez.
/// - Engelleme (deny) ACE'leri erişimi yalnız daraltır; yok sayılır.
/// - Başka türde ACE (nesne, geri çağırma, …) reddedilir.
pub fn evaluate(desc: &SecurityDescription) -> Result<(), SecurityRejection> {
    if !trusted(&TRUSTED_OWNERS, &desc.owner) {
        return Err(SecurityRejection::UntrustedOwner {
            sid: desc.owner.clone(),
        });
    }
    let Some(dacl) = &desc.dacl else {
        return Err(SecurityRejection::NullDacl);
    };
    for ace in dacl {
        match ace.ace_type {
            ACE_DENY => continue,
            ACE_ALLOW => {}
            other => return Err(SecurityRejection::UnsupportedAce { ace_type: other }),
        }
        if ace.flags & ACE_FLAG_INHERIT_ONLY != 0 {
            continue;
        }
        let write_bits = ace.mask & WRITE_LIKE_MASK;
        if write_bits != 0 && !trusted(&TRUSTED_WRITERS, &ace.sid) {
            return Err(SecurityRejection::WritableBy {
                sid: ace.sid.clone(),
                mask: write_bits,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "S-1-5-32-545";
    const EVERYONE: &str = "S-1-1-0";
    const AUTH_USERS: &str = "S-1-5-11";
    const SOME_USER: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";
    /// FILE_GENERIC_READ | FILE_GENERIC_EXECUTE (Program Files'ta Users için tipik).
    const READ_EXECUTE: u32 = 0x0012_00A9;
    const FULL: u32 = 0x001F_01FF;
    const MODIFY: u32 = 0x0013_01BF;

    fn allow(sid: &str, mask: u32) -> Ace {
        Ace {
            ace_type: ACE_ALLOW,
            flags: 0,
            mask,
            sid: sid.into(),
        }
    }

    fn program_files_like() -> SecurityDescription {
        SecurityDescription {
            owner: SID_ADMINISTRATORS.into(),
            dacl: Some(vec![
                allow(SID_SYSTEM, FULL),
                allow(SID_ADMINISTRATORS, FULL),
                allow(SID_TRUSTED_INSTALLER, FULL),
                allow(USERS, READ_EXECUTE),
                allow("S-1-15-2-1", READ_EXECUTE),
                Ace {
                    flags: ACE_FLAG_INHERIT_ONLY | 0x03,
                    ..allow(SID_CREATOR_OWNER, GENERIC_ALL)
                },
            ]),
        }
    }

    #[test]
    fn default_program_files_acl_is_accepted() {
        assert_eq!(evaluate(&program_files_like()), Ok(()));
        for owner in TRUSTED_OWNERS {
            let d = SecurityDescription {
                owner: owner.to_ascii_lowercase(),
                ..program_files_like()
            };
            assert_eq!(evaluate(&d), Ok(()), "{owner}");
        }
    }

    #[test]
    fn untrusted_owner_and_null_dacl_are_rejected() {
        for owner in [SOME_USER, USERS, SID_LOCAL_SERVICE, EVERYONE, ""] {
            let d = SecurityDescription {
                owner: owner.into(),
                ..program_files_like()
            };
            assert_eq!(
                evaluate(&d),
                Err(SecurityRejection::UntrustedOwner { sid: owner.into() })
            );
        }
        let d = SecurityDescription {
            dacl: None,
            ..program_files_like()
        };
        assert_eq!(evaluate(&d), Err(SecurityRejection::NullDacl));
        // Boş DACL: kimse erişemez (okuma aşamasında başarısız olur) ama yazılamaz.
        let d = SecurityDescription {
            dacl: Some(vec![]),
            ..program_files_like()
        };
        assert_eq!(evaluate(&d), Ok(()));
    }

    #[test]
    fn any_write_like_right_for_an_untrusted_sid_is_rejected() {
        let principals = [USERS, EVERYONE, AUTH_USERS, SOME_USER, SID_LOCAL_SERVICE];
        let rights = [
            FILE_WRITE_DATA,
            FILE_APPEND_DATA,
            FILE_WRITE_EA,
            FILE_DELETE_CHILD,
            FILE_WRITE_ATTRIBUTES,
            DELETE,
            WRITE_DAC,
            WRITE_OWNER,
            GENERIC_WRITE,
            GENERIC_ALL,
            MODIFY,
            FULL,
        ];
        for sid in principals {
            for right in rights {
                let mut d = program_files_like();
                d.dacl
                    .as_mut()
                    .unwrap()
                    .push(allow(sid, READ_EXECUTE | right));
                match evaluate(&d) {
                    Err(SecurityRejection::WritableBy { sid: s, mask }) => {
                        assert_eq!(s, sid);
                        assert_ne!(mask & right & WRITE_LIKE_MASK, 0, "{sid} {right:#x}");
                    }
                    other => panic!("{sid} {right:#x}: {other:?}"),
                }
            }
            // Yalnız okuma/çalıştırma: kabul.
            let mut d = program_files_like();
            d.dacl.as_mut().unwrap().push(allow(sid, READ_EXECUTE));
            assert_eq!(evaluate(&d), Ok(()), "{sid}");
        }
    }

    #[test]
    fn inherit_only_and_deny_aces_do_not_grant_access_to_the_object() {
        let mut d = program_files_like();
        let dacl = d.dacl.as_mut().unwrap();
        dacl.push(Ace {
            flags: ACE_FLAG_INHERIT_ONLY,
            ..allow(USERS, FULL)
        });
        dacl.push(Ace {
            ace_type: ACE_DENY,
            ..allow(EVERYONE, FULL)
        });
        assert_eq!(evaluate(&d), Ok(()));
    }

    #[test]
    fn unknown_ace_types_are_rejected() {
        for ace_type in [2u8, 5, 9, 11, 0x13, 255] {
            let mut d = program_files_like();
            d.dacl.as_mut().unwrap().push(Ace {
                ace_type,
                ..allow(USERS, READ_EXECUTE)
            });
            assert_eq!(
                evaluate(&d),
                Err(SecurityRejection::UnsupportedAce { ace_type })
            );
        }
    }
}
