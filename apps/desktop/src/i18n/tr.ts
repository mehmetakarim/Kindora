// Kullanıcıya görünen sabit P1.C metinleri (yerelleştirilebilir). Başka bir dil
// eklenirse aynı anahtarlarla yeni bir dosya oluşturulur; bileşenler metni
// doğrudan değil bu tablodan okur.

export const tr = {
  filiz: {
    normal: "Bugün güzel ilerliyorsun!",
    breakSoon: "Birazdan kısa bir mola veriyoruz.",
    breakFinal: "Çalışmanı kaydetmek için iyi bir zaman.",
    breakNow: "Gözlerini dinlendirmeye ne dersin?",
    breakDone: "Hazırsan devam edebiliriz!",
    limitReached: "Bugünkü planlanan süren doldu. Dilersen biraz dinlenebilirsin.",
    outsideHours: "Şu an bilgisayar saati değil. Başka bir şeyle ilgilenmeye ne dersin?",
    unmeasured: "Şu an kullanım süreni ölçemiyorum; ölçemediğim süre sayılmaz.",
  },
  notice: {
    BREAK_FIRST_WARNING: (left: string) => `Molaya yaklaşık ${left} kaldı.`,
    BREAK_FINAL_WARNING: (left: string) =>
      `Molaya yaklaşık ${left} kaldı. Çalışmanı kaydedebilirsin.`,
    BREAK_STARTED: "Mola zamanı. Ekrandan biraz uzaklaşabilirsin; hiçbir şey kapanmadı.",
    BREAK_COMPLETED: "Mola tamamlandı.",
    LIMIT_REACHED: "Bugünkü planlanan kullanım süresi doldu. Bilgisayar kilitlenmez.",
    dismiss: "Kapat",
  },
  // P1.E.7 — durum kartı. Çocuğa dönük, kısa ve cezalandırıcı olmayan cümleler.
  status: {
    heading: "Bugün",
    usageToday: (duration: string) => `Bugün bilgisayarını ${duration} kullandın.`,
    usageUnavailable: "Kullanım süren şu anda gösterilemiyor.",
    tracking: {
      ACTIVE: "Kindora şu anda kullanımını takip ediyor.",
      IDLE: "Şu anda boştasın; boşta geçen süre kullanımına eklenmez.",
      SESSION_LOCKED: "Oturum kilitliyken süre sayılmaz.",
      SUSPENDED: "Bilgisayar uykudayken süre sayılmaz.",
      UNKNOWN: "Kindora şu anda kullanımını ölçemiyor; ölçülemeyen süre sayılmaz.",
    },
    title: {
      ALLOWED: "Her şey yolunda!",
      BREAK: "Mola zamanı! Biraz dinlenebilirsin.",
      LIMIT_REACHED: "Bugünkü bilgisayar süren doldu.",
      OUTSIDE_HOURS: "Şu an bilgisayar saati değil.",
      UNAVAILABLE: "Kindora bilgileri şu anda gösteremiyor.",
      NO_LINK: "Kindora bağlantısı geçici olarak kullanılamıyor.",
      STARTING: "Kindora hazırlanıyor…",
      CLOSING: "Kindora kapanıyor.",
    },
    text: {
      ALLOWED: "Şu anda bilgisayarı kullanabilirsin.",
      BREAK: "",
      LIMIT_REACHED: "Yarın yeni süren olacak. Dilersen şimdi biraz dinlenebilirsin.",
      OUTSIDE_HOURS: "",
      UNAVAILABLE: "Bir şey yapmana gerek yok; Kindora kendiliğinden yeniden deneyecek.",
      NO_LINK:
        "Kullanım süren ve mola bilgin şu anda gösterilemiyor. Bir şey yapmana gerek yok; Kindora kendiliğinden yeniden bağlanacak.",
      STARTING: "Birazdan bilgilerin burada görünecek.",
      CLOSING: "Görüşmek üzere!",
    },
    chip: {
      ALLOWED: "Kullanabilirsin",
      BREAK: "Mola",
      LIMIT_REACHED: "Süre doldu",
      OUTSIDE_HOURS: "Bilgisayar saati dışı",
      UNAVAILABLE: "Bilgi alınamıyor",
      NO_LINK: "Bağlantı yok",
      STARTING: "Bağlanıyor",
      CLOSING: "Kapanıyor",
    },
    /** Politika hatırlatması olan mola (ekran kapanmaz). */
    breakReminder: "Ekrandan biraz uzaklaşabilirsin; hiçbir şey kapanmadı.",
    outside: {
      today: (clock: string) => `Bilgisayar saatin bugün ${clock}'de başlıyor.`,
      tomorrow: (clock: string) => `Bilgisayar saatin yarın ${clock}'de başlıyor.`,
      later: "Bilgisayar saatin başka bir gün başlıyor.",
      none: "Bu hafta için bilgisayar saati belirlenmemiş.",
    },
    dayKind: { WEEKDAY: "hafta içi", WEEKEND: "hafta sonu" },
    facts: {
      remaining: "Bugün kalan hakkın",
      remainingNone: "Süren doldu",
      limit: (limit: string) => `Günlük hakkın: ${limit}`,
      nextBreak: "Sıradaki mola",
      nextBreakNow: "Şimdi",
      nextBreakIn: (left: string) => `${left} kullanım sonra`,
      breakRule: (every: string, length: string) => `Her ${every} kullanımda ${length} mola.`,
      hours: "Bugünkü bilgisayar saatlerin",
      hoursAny: "Bugün saat sınırı yok",
      hoursNone: "Bugün bilgisayar saati yok",
    },
    notes: {
      degraded: "Bu bilgiler şu anda kesin olmayabilir.",
      policyProblem: "Kalan hakkın ve saatlerin şu anda doğrulanamıyor.",
      restrictionUnknown: "Mola ekranı bilgisi şu anda alınamıyor.",
    },
    meta: {
      policy: "Kurallar",
      lastMeasured: "Son ölçüm",
    },
    countdown: (clock: string) => `Molanın bitmesine ${clock} kaldı.`,
    countdownEnding: "Molan bitmek üzere.",
    countdownStale: "Kalan süre güncelleniyor…",
    readOnly:
      "Bu ekran yalnız bilgi verir; buradan kurallar değiştirilemez, mola başlatılamaz veya bitirilemez.",
  },
  diag: {
    policyInvalid: "Doğrulanamadı",
    policyMissing: "Agent politika sonucu göndermiyor (eski sürüm)",
    displayOnly: "yalnız gösterim (kısıtlama uygulanmaz)",
  },
  usage: {
    ACTIVE: "Kullanılıyor",
    IDLE: "Boşta",
    SESSION_LOCKED: "Oturum kilitli",
    SUSPENDED: "Uyku modunda",
    UNKNOWN: "Ölçülemiyor",
  },
  unknownReason: {
    NO_HELPER: "Oturum yardımcısı rapor göndermiyor",
    STALE_REPORT: "Oturum yardımcısının raporu eski",
    IDLE_API_FAILED: "Windows etkinlik bilgisi alınamadı",
    LOCK_STATE_QUERY_FAILED: "Oturum kilidi durumu okunamadı",
    LOCK_STATE_UNKNOWN: "Oturum kilidi durumu belirsiz",
    NO_CONSOLE_SESSION: "Etkin konsol oturumu yok",
    STARTING: "Ölçüm başlıyor",
  } as Record<string, string>,
  reporterKind: {
    BACKGROUND_LOGON_TASK: "Arka plan yardımcısı (oturum açılışı görevi)",
    BACKGROUND_MANUAL: "Arka plan yardımcısı (elle başlatıldı)",
    DESKTOP_BRIDGE: "Masaüstü köprüsü (yedek; yalnız bu pencere açıkken)",
    ONE_SHOT: "Tek seferlik rapor (tanılama)",
    unspecified: "Rolünü bildirmeyen eski yardımcı",
  },
  background: {
    on: "Arka plan ölçümü açık — pencere kapalıyken de süre ölçülür.",
    windowOnly: "Arka plan yardımcısı çalışmıyor — süre yalnız bu pencere açıkken ölçülüyor.",
    none: "Ölçüm yapan yardımcı yok — ölçülemeyen süre kullanım sayılmaz.",
  },
  policySource: {
    BUILTIN_DEFAULT: "Test varsayılanları (ebeveyn tercihi değil)",
    DEV_FILE: "DEV test politikası",
  },
  policyStatus: {
    OK: "Geçerli",
    INVALID_KEPT_LAST: "Politika dosyası bozuk — son geçerli kurallar kullanılıyor",
    INVALID_USING_DEFAULT: "Politika dosyası bozuk — test varsayılanları kullanılıyor",
    VERSION_REJECTED: "Eski sürüm reddedildi — son geçerli kurallar kullanılıyor",
  },
} as const;
