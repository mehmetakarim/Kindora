//! Monitör yerleşimi: hangi monitörde hangi pencere olmalı (P1.E.6B.2,
//! ADR-0016 §24).
//!
//! Bu dosya platformdan bağımsızdır: monitör listesi dışarıdan verilir (Windows
//! API'sinden veya yalnız DEV/CI için bir benzetim dosyasından) ve çıktı, UI iş
//! parçacığının uygulayacağı işlem listesidir. Pencere API'si çağrılmaz.
//!
//! Kurallar:
//!
//! - Her pencere **tek bir monitörün çalışma alanını** (görev çubuğu hariç)
//!   kaplar; iki monitöre taşmaz.
//! - Yerleşim değiştiğinde süreç yeniden başlatılmaz: var olan pencereler
//!   taşınır, eksikler oluşturulur, monitörü kalmayanlar yok edilir.
//! - İşlemler **önce oluştur, sonra taşı, en son yok et** sırasındadır: hedef
//!   boş değilken pencere kümesi hiçbir an boş kalmaz.

/// Ölçeksiz (%100) DPI.
pub const BASE_DPI: u32 = 96;
/// Aynı anda en çok bu kadar monitöre pencere açılır; fazlası kayda geçer.
pub const MAX_WINDOWS: usize = 8;
/// Normal boyutlu pencerenin / birincil monitör penceresinin anahtarı.
pub const KEY_NORMAL: &str = "normal";
pub const KEY_PRIMARY: &str = "primary";

/// Ekran dikdörtgeni (sanal masaüstü koordinatları, piksel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// İki dikdörtgenin ortak alanı var mı (kenar teması sayılmaz).
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// Etkin bir monitör.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// Aygıt adı (`\\.\DISPLAY1`); çözünürlük değişse de aynı kalır.
    pub name: String,
    /// Çalışma alanı: görev çubuğu ve yerleşik araç çubukları hariç.
    pub work: Rect,
    /// Etkin DPI (96 = %100, 120 = %125, 144 = %150).
    pub dpi: u32,
    pub primary: bool,
}

/// Ekranın görünümü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Normal boyutlu tanılama penceresi (P1.E.6A).
    #[default]
    Normal,
    /// Yalnız birincil monitörün çalışma alanı (P1.E.6B.1).
    FullPrimary,
    /// Etkin her monitörün çalışma alanı, monitör başına ayrı pencere.
    AllMonitors,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Normal => "normal",
            Mode::FullPrimary => "full_primary",
            Mode::AllMonitors => "all_monitors",
        }
    }
}

/// Olması gereken bir pencere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Pencerenin kimliği: monitör adı, [`KEY_PRIMARY`] veya [`KEY_NORMAL`].
    pub key: String,
    /// Kaplanacak çalışma alanı. `None`: normal boyutlu, konumu yönetilmeyen
    /// pencere.
    pub rect: Option<Rect>,
    pub dpi: u32,
}

impl Target {
    pub fn is_full(&self) -> bool {
        self.rect.is_some()
    }
}

/// Uygulanacak işlem. `index`: var olan pencere listesindeki sıra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Create(Target),
    Move { index: usize, target: Target },
    Destroy { index: usize },
}

fn clamp_dpi(dpi: u32) -> u32 {
    if (48..=960).contains(&dpi) {
        dpi
    } else {
        BASE_DPI
    }
}

/// Kullanılamayan girdileri ayıklar: boş alanlı monitörler, yinelenen adlar ve
/// daha önceki bir monitörle **örtüşen** çalışma alanları (çoğaltılmış ekran)
/// atılır; DPI makul aralıkta değilse %100 sayılır. Birincil monitör başa alınır.
pub fn sanitize(monitors: &[Monitor]) -> Vec<Monitor> {
    let mut sorted: Vec<&Monitor> = monitors.iter().collect();
    sorted.sort_by_key(|m| (!m.primary, m.work.x, m.work.y, m.name.clone()));
    let mut out: Vec<Monitor> = Vec::new();
    for m in sorted {
        if m.work.w <= 0 || m.work.h <= 0 || m.name.is_empty() {
            continue;
        }
        if out
            .iter()
            .any(|o| o.name == m.name || o.work.overlaps(&m.work))
        {
            continue;
        }
        out.push(Monitor {
            dpi: clamp_dpi(m.dpi),
            // Tek birincil monitör: ilk sıradaki.
            primary: m.primary && out.is_empty(),
            ..m.clone()
        });
    }
    out
}

fn normal_target(monitors: &[Monitor]) -> Target {
    Target {
        key: KEY_NORMAL.into(),
        rect: None,
        dpi: monitors.first().map_or(BASE_DPI, |m| m.dpi),
    }
}

/// Verilen monitörlerde olması gereken pencereler.
///
/// `allow_empty`: monitör yoksa hiç pencere olmasın (yalnız benzetim). Aksi
/// halde monitör okunamadığında **normal boyutlu** pencereye düşülür (ekranı
/// kaplamaz: güvenli yön).
pub fn targets(mode: Mode, monitors: &[Monitor], allow_empty: bool) -> Vec<Target> {
    let monitors = sanitize(monitors);
    if mode == Mode::Normal {
        return vec![normal_target(&monitors)];
    }
    if monitors.is_empty() {
        return if allow_empty {
            Vec::new()
        } else {
            vec![normal_target(&monitors)]
        };
    }
    match mode {
        Mode::Normal => unreachable!("yukarıda döndü"),
        // `sanitize` birincil monitörü başa alır; birincil işaretli monitör
        // yoksa ilk monitör kullanılır.
        Mode::FullPrimary => vec![Target {
            key: KEY_PRIMARY.into(),
            rect: Some(monitors[0].work),
            dpi: monitors[0].dpi,
        }],
        Mode::AllMonitors => monitors
            .iter()
            .take(MAX_WINDOWS)
            .map(|m| Target {
                key: m.name.clone(),
                rect: Some(m.work),
                dpi: m.dpi,
            })
            .collect(),
    }
}

/// Var olan pencereleri hedefe getiren işlemler.
///
/// `force`: gerçek bir ekran değişikliği bildirimi geldi; konumu yönetilen her
/// pencere hedefi aynı görünse de yeniden yerleştirilir (Windows pencereyi
/// başka monitöre taşımış olabilir). `force` değilken yalnız fark uygulanır:
/// kullanıcının taşıdığı pencereyle "kavga" edilmez.
pub fn plan(existing: &[Target], wanted: &[Target], force: bool) -> Vec<Op> {
    let mut creates = Vec::new();
    let mut moves = Vec::new();
    let mut destroys = Vec::new();
    for w in wanted {
        match existing.iter().position(|e| e.key == w.key) {
            None => creates.push(Op::Create(w.clone())),
            Some(index) => {
                let e = &existing[index];
                if e != w || (force && w.rect.is_some()) {
                    moves.push(Op::Move {
                        index,
                        target: w.clone(),
                    });
                }
            }
        }
    }
    // Yok etme işlemleri büyük sıradan küçüğe: uygulayan taraf listeden
    // çıkarırken sıralar kaymaz.
    for (index, e) in existing.iter().enumerate().rev() {
        if !wanted.iter().any(|w| w.key == e.key) {
            destroys.push(Op::Destroy { index });
        }
    }
    creates.into_iter().chain(moves).chain(destroys).collect()
}

/// Bir uzunluğu %100 ölçekten verilen DPI'ya çevirir.
pub fn scale(px: i32, dpi: u32) -> i32 {
    ((i64::from(px) * i64::from(clamp_dpi(dpi)) + i64::from(BASE_DPI) / 2) / i64::from(BASE_DPI))
        as i32
}

/// Tam boyutlu görünümde bir bloğun yazı yüksekliği (piksel): istemci
/// yüksekliğinin binde `permille` kadarı; en az `min_px` (%100 ölçekte), bu alt
/// sınır DPI ile ölçeklenir. Böylece küçük ama yüksek ölçekli ekranda metin
/// okunabilir kalır.
pub fn full_font_px(client_h: i32, permille: i32, min_px: i32, dpi: u32) -> i32 {
    (client_h.saturating_mul(permille) / 1000).max(scale(min_px, dpi))
}

/// DEV/CI monitör benzetim dosyasını çözer.
///
/// Satır biçimi: `ad sol üst genişlik yükseklik dpi [primary]`. `#` ile
/// başlayan satırlar ve boş satırlar atlanır. Tek başına `none` satırı "hiç
/// monitör yok" demektir. Hatalı dosya `Err` döner; çağıran gerçek monitörlere
/// düşer.
pub fn parse_display_file(text: &str) -> Result<Vec<Monitor>, String> {
    let mut out = Vec::new();
    let mut none = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "none" {
            none = true;
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if !(6..=7).contains(&parts.len()) {
            return Err(format!("line {}: expected 6 or 7 fields", n + 1));
        }
        let num = |i: usize| -> Result<i32, String> {
            parts[i]
                .parse::<i32>()
                .map_err(|_| format!("line {}: field {} is not a number", n + 1, i + 1))
        };
        let (x, y, w, h, dpi) = (num(1)?, num(2)?, num(3)?, num(4)?, num(5)?);
        if w <= 0 || h <= 0 || !(48..=960).contains(&dpi) {
            return Err(format!("line {}: size or dpi out of range", n + 1));
        }
        let primary = match parts.get(6) {
            None => false,
            Some(&"primary") => true,
            Some(_) => return Err(format!("line {}: unknown flag", n + 1)),
        };
        out.push(Monitor {
            name: parts[0].to_string(),
            work: Rect { x, y, w, h },
            dpi: dpi as u32,
            primary,
        });
    }
    if none && !out.is_empty() {
        return Err("`none` cannot be combined with monitors".into());
    }
    if !none && out.is_empty() {
        return Err("no monitor lines".into());
    }
    Ok(out)
}

/// Kayıt için kısa yerleşim özeti: `ad:sol,üst,GxY@dpi;…`.
pub fn describe(targets: &[Target]) -> String {
    if targets.is_empty() {
        return "-".into();
    }
    targets
        .iter()
        .map(|t| match t.rect {
            Some(r) => format!(
                "{}:{},{},{}x{}@{}",
                t.key.trim_start_matches(r"\\.\"),
                r.x,
                r.y,
                r.w,
                r.h,
                t.dpi
            ),
            None => format!("{}@{}", t.key, t.dpi),
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, y: i32, w: i32, h: i32, dpi: u32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            work: Rect { x, y, w, h },
            dpi,
            primary,
        }
    }

    /// Lenovo'da ölçülen düzen: 2560×1540 @%125 (ana) + 1920×1032 @%100.
    fn lenovo() -> Vec<Monitor> {
        vec![
            mon("D2", 2560, 0, 1920, 1032, 96, false),
            mon("D1", 0, 0, 2560, 1540, 120, true),
        ]
    }

    fn full(key: &str, x: i32, y: i32, w: i32, h: i32, dpi: u32) -> Target {
        Target {
            key: key.into(),
            rect: Some(Rect { x, y, w, h }),
            dpi,
        }
    }

    #[test]
    fn normal_mode_is_one_unmanaged_window_whatever_the_monitors_are() {
        for mons in [vec![], lenovo()] {
            let t = targets(Mode::Normal, &mons, false);
            assert_eq!(t.len(), 1);
            assert_eq!(t[0].key, KEY_NORMAL);
            assert!(!t[0].is_full());
        }
        assert_eq!(targets(Mode::Normal, &lenovo(), false)[0].dpi, 120);
    }

    #[test]
    fn full_primary_uses_only_the_primary_work_area() {
        let t = targets(Mode::FullPrimary, &lenovo(), false);
        assert_eq!(t, vec![full(KEY_PRIMARY, 0, 0, 2560, 1540, 120)]);
        // Birincil işaretli monitör yoksa ilk monitör.
        let mut m = lenovo();
        m[1].primary = false;
        let t = targets(Mode::FullPrimary, &m, false);
        assert_eq!(t[0].rect.unwrap().w, 2560);
    }

    #[test]
    fn all_monitors_gives_one_window_per_work_area_without_overlap() {
        let t = targets(Mode::AllMonitors, &lenovo(), false);
        assert_eq!(
            t,
            vec![
                full("D1", 0, 0, 2560, 1540, 120),
                full("D2", 2560, 0, 1920, 1032, 96)
            ]
        );
        let (a, b) = (t[0].rect.unwrap(), t[1].rect.unwrap());
        assert!(!a.overlaps(&b), "pencereler birbirine taşmamalı");
    }

    #[test]
    fn unusable_monitors_are_dropped() {
        let mons = vec![
            mon("A", 0, 0, 1920, 1040, 96, true),
            mon("A", 1920, 0, 1920, 1040, 96, false), // yinelenen ad
            mon("B", 0, 0, 1920, 1040, 96, false),    // çoğaltılmış ekran
            mon("C", 4000, 0, 0, 1040, 96, false),    // boş alan
            mon("D", 1920, 0, 1280, 984, 7, false),   // saçma DPI → %100
        ];
        let t = targets(Mode::AllMonitors, &mons, false);
        assert_eq!(
            t,
            vec![
                full("A", 0, 0, 1920, 1040, 96),
                full("D", 1920, 0, 1280, 984, 96)
            ]
        );
    }

    #[test]
    fn no_monitor_falls_back_to_the_normal_window_unless_simulated() {
        for mode in [Mode::FullPrimary, Mode::AllMonitors] {
            let t = targets(mode, &[], false);
            assert_eq!(t.len(), 1);
            assert!(!t[0].is_full(), "okunamayan ekranda tam boyut açılmaz");
            assert!(targets(mode, &[], true).is_empty());
        }
    }

    #[test]
    fn window_count_is_capped() {
        let mons: Vec<Monitor> = (0..12)
            .map(|i| mon(&format!("M{i:02}"), i * 800, 0, 800, 600, 96, i == 0))
            .collect();
        assert_eq!(targets(Mode::AllMonitors, &mons, false).len(), MAX_WINDOWS);
    }

    #[test]
    fn plan_creates_everything_first_time() {
        let wanted = targets(Mode::AllMonitors, &lenovo(), false);
        let ops = plan(&[], &wanted, false);
        assert_eq!(
            ops,
            vec![Op::Create(wanted[0].clone()), Op::Create(wanted[1].clone())]
        );
        assert!(plan(&wanted, &wanted, false).is_empty(), "değişiklik yok");
    }

    #[test]
    fn second_monitor_added_and_removed() {
        let one = targets(Mode::AllMonitors, &lenovo()[1..], false);
        let two = targets(Mode::AllMonitors, &lenovo(), false);
        assert_eq!(plan(&one, &two, false), vec![Op::Create(two[1].clone())]);
        assert_eq!(plan(&two, &one, false), vec![Op::Destroy { index: 1 }]);
    }

    #[test]
    fn resolution_scale_and_work_area_changes_move_the_same_window() {
        let before = targets(Mode::AllMonitors, &lenovo(), false);
        let mut m = lenovo();
        m[1].work = Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1040,
        }; // çözünürlük
        m[1].dpi = 144; // ölçek
        m[0].work = Rect {
            x: 1920,
            y: 48,
            w: 1920,
            h: 1032,
        }; // görev çubuğu üste alındı
        let after = targets(Mode::AllMonitors, &m, false);
        assert_eq!(
            plan(&before, &after, false),
            vec![
                Op::Move {
                    index: 0,
                    target: after[0].clone()
                },
                Op::Move {
                    index: 1,
                    target: after[1].clone()
                },
            ]
        );
    }

    #[test]
    fn primary_change_keeps_one_window_per_monitor() {
        let before = targets(Mode::AllMonitors, &lenovo(), false);
        // İkinci ekran ana ekran yapıldı: koordinatlar kayar, adlar aynı kalır.
        let swapped = vec![
            mon("D2", 0, 0, 1920, 1032, 96, true),
            mon("D1", -2560, 0, 2560, 1540, 120, false),
        ];
        let after = targets(Mode::AllMonitors, &swapped, false);
        let ops = plan(&before, &after, false);
        assert_eq!(ops.len(), 2);
        assert!(ops.iter().all(|o| matches!(o, Op::Move { .. })));
        // Tek monitör kipinde pencere yeni birincil monitörü izler.
        let p0 = targets(Mode::FullPrimary, &lenovo(), false);
        let p1 = targets(Mode::FullPrimary, &swapped, false);
        assert_eq!(
            plan(&p0, &p1, false),
            vec![Op::Move {
                index: 0,
                target: full(KEY_PRIMARY, 0, 0, 1920, 1032, 96)
            }]
        );
    }

    #[test]
    fn replacing_every_monitor_never_leaves_the_set_empty() {
        let before = targets(Mode::AllMonitors, &lenovo(), false);
        let after = targets(
            Mode::AllMonitors,
            &[mon("D9", 0, 0, 1280, 680, 96, true)],
            false,
        );
        let ops = plan(&before, &after, false);
        assert!(matches!(ops[0], Op::Create(_)), "önce oluşturulur: {ops:?}");
        assert_eq!(
            &ops[1..],
            &[Op::Destroy { index: 1 }, Op::Destroy { index: 0 }]
        );
    }

    #[test]
    fn forced_layout_repositions_managed_windows_only() {
        let all = targets(Mode::AllMonitors, &lenovo(), false);
        assert_eq!(plan(&all, &all, true).len(), 2);
        let normal = targets(Mode::Normal, &lenovo(), false);
        assert!(
            plan(&normal, &normal, true).is_empty(),
            "normal pencere taşınmaz"
        );
    }

    #[test]
    fn losing_all_monitors_falls_back_or_empties() {
        let all = targets(Mode::AllMonitors, &lenovo(), false);
        // Gerçek ekran okunamadı: normal pencere açılır, tam boyutlular kalkar.
        let fallback = targets(Mode::AllMonitors, &[], false);
        let ops = plan(&all, &fallback, true);
        assert!(matches!(&ops[0], Op::Create(t) if !t.is_full()));
        assert_eq!(ops.len(), 3);
        // Benzetimde "monitör yok": hiçbir pencere kalmaz.
        let ops = plan(&all, &targets(Mode::AllMonitors, &[], true), true);
        assert_eq!(
            ops,
            vec![Op::Destroy { index: 1 }, Op::Destroy { index: 0 }]
        );
    }

    #[test]
    fn scaling_matches_windows_percentages() {
        assert_eq!(scale(520, 96), 520);
        assert_eq!(scale(520, 120), 650);
        assert_eq!(scale(300, 144), 450);
        assert_eq!(scale(14, 120), 18);
        assert_eq!(scale(14, 0), 14, "geçersiz DPI %100 sayılır");
    }

    #[test]
    fn full_size_text_stays_readable_at_every_scale() {
        // Büyük ekranda oran, küçük ekranda DPI ile ölçeklenen alt sınır geçerli.
        assert_eq!(full_font_px(1540, 64, 26, 120), 98);
        assert_eq!(full_font_px(300, 64, 26, 96), 26);
        assert_eq!(full_font_px(300, 64, 26, 120), 33);
        assert_eq!(full_font_px(300, 64, 26, 144), 39);
        for dpi in [96, 120, 144] {
            for h in [600, 1032, 1540] {
                // En küçük blok (yardım / DEV satırı) %100'de 14 pikselden,
                // ölçekli ekranda karşılığından küçük olmaz.
                assert!(full_font_px(h, 26, 14, dpi) >= scale(14, dpi));
            }
        }
    }

    #[test]
    fn display_file_is_parsed_strictly() {
        let text = "# iki monitör\nD1 0 0 2560 1540 120 primary\n\nD2 2560 0 1920 1032 96\n";
        let m = parse_display_file(text).unwrap();
        assert_eq!(m.len(), 2);
        assert!(m[0].primary && !m[1].primary);
        assert_eq!(m[1].work.x, 2560);
        assert_eq!(parse_display_file("none\n").unwrap(), vec![]);
        for bad in [
            "",
            "D1 0 0 100",
            "D1 0 0 x 100 96",
            "D1 0 0 0 100 96",
            "D1 0 0 100 100 5",
            "D1 0 0 100 100 96 main",
            "none\nD1 0 0 100 100 96",
        ] {
            assert!(parse_display_file(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn layout_description_is_compact() {
        let t = targets(
            Mode::AllMonitors,
            &[mon(r"\\.\DISPLAY1", 0, 0, 1024, 728, 96, true)],
            false,
        );
        assert_eq!(describe(&t), "DISPLAY1:0,0,1024x728@96");
        assert_eq!(describe(&[]), "-");
        assert_eq!(describe(&targets(Mode::Normal, &[], false)), "normal@96");
    }
}
